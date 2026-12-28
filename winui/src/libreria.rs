//! I fumetti già scaricati nella cartella di salvataggio, con la prima pagina come copertina.
//! Pescatore li mette in `cartella\<sito>\<nome>\`: un file `.cbr` o le immagini sciolte.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

use pescatore_nucleo::sito::{Sito, icona, siti};

/// Quanti se ne mostrano, i più recenti.
const QUANTI: usize = 60;
/// Il doppio della griglia (170 px), per gli schermi ad alta densità.
const ALTEZZA: u32 = 340;

#[derive(Clone)]
pub struct Fumetto {
    pub titolo: String,
    /// Il `.cbr`, il video, o la cartella con le immagini.
    pub percorso: PathBuf,
    pub copertina: Option<Arc<[u8]>>,
    /// La cartella del sito da cui viene, e la sua icona.
    pub sito: String,
    pub icona: Option<Arc<[u8]>>,
}

fn e_immagine(nome: &str) -> bool {
    let nome = nome.to_ascii_lowercase();
    [".jpg", ".jpeg", ".png", ".webp", ".gif"]
        .iter()
        .any(|e| nome.ends_with(e))
}

/// Un video finito: `.mp4`, o `.ts` che non sia uno dei pezzi numerati dello scarico.
pub fn e_video(percorso: &Path) -> bool {
    let estensione = |e: &str| percorso.extension().is_some_and(|x| x.eq_ignore_ascii_case(e));
    let numerato = percorso
        .file_stem()
        .is_some_and(|n| n.to_string_lossy().chars().all(|c| c.is_ascii_digit()));
    estensione("mp4") || (estensione("ts") && !numerato)
}

fn prima_nel_cbr(cbr: &Path) -> Option<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(fs::File::open(cbr).ok()?).ok()?;
    let nome = zip
        .file_names()
        .filter_map(Result::ok)
        .filter(|n| e_immagine(n))
        .min()?
        .to_string();
    let mut byte = Vec::new();
    zip.by_name(&nome).ok()?.read_to_end(&mut byte).ok()?;
    Some(byte)
}

fn immagini(cartella: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(cartella)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && e_immagine(&p.to_string_lossy()))
        .collect();
    v.sort();
    v
}

/// La prima pagina, rimpicciolita e in JPEG; `None` se non c'è o non si legge.
pub fn copertina(percorso: &Path) -> Option<Arc<[u8]>> {
    static GIA_FATTE: OnceLock<Mutex<HashMap<PathBuf, Option<Arc<[u8]>>>>> = OnceLock::new();
    let cache = GIA_FATTE.get_or_init(Default::default);
    if let Some(c) = cache.lock().ok()?.get(percorso) {
        return c.clone();
    }
    let fatta = (|| {
        let byte = if e_video(percorso) {
            // La copertina scaricata insieme alla scheda.
            fs::read(percorso.with_extension("jpg")).ok()?
        } else if percorso.is_dir() {
            fs::read(immagini(percorso).first()?).ok()?
        } else {
            prima_nel_cbr(percorso)?
        };
        let piccola = image::load_from_memory(&byte)
            .ok()?
            .thumbnail(ALTEZZA, ALTEZZA)
            .to_rgb8();
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 85)
            .encode_image(&piccola)
            .ok()?;
        Some(Arc::<[u8]>::from(jpeg))
    })();
    cache
        .lock()
        .ok()?
        .insert(percorso.to_path_buf(), fatta.clone());
    fatta
}

/// L'icona del sito come PNG piccolo, chiesta una volta sola; va fatto fuori dalla finestra.
pub fn icona_del_sito(sito: &dyn Sito) -> Option<Arc<[u8]>> {
    static GIA_PRESE: OnceLock<Mutex<HashMap<&'static str, Arc<[u8]>>>> = OnceLock::new();
    let cache = GIA_PRESE.get_or_init(Default::default);
    if let Some(i) = cache.lock().ok()?.get(sito.nome()) {
        return Some(i.clone());
    }
    let piccola = image::load_from_memory(&icona(sito)?).ok()?.thumbnail(64, 64);
    let mut png = Vec::new();
    piccola
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    let png = Arc::<[u8]>::from(png);
    cache.lock().ok()?.insert(sito.nome(), png.clone());
    Some(png)
}

/// I fumetti nella cartella, dal più recente; legge i file, quindi va fatto fuori dalla finestra.
pub fn leggi(cartella: &Path) -> Vec<Fumetto> {
    let sottocartelle = |p: &Path| -> Vec<PathBuf> {
        fs::read_dir(p)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect()
    };
    let quando = |p: &Path| {
        fs::metadata(p)
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH)
    };
    let mut trovati: Vec<(SystemTime, String, PathBuf)> = Vec::new();
    for sito in sottocartelle(cartella) {
        for nome in sottocartelle(&sito) {
            let cbr = fs::read_dir(&nome)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cbr")));
            let video = fs::read_dir(&nome)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .find(|p| e_video(p));
            if let Some(file) = cbr.or(video) {
                let titolo = file.file_stem().unwrap_or_default().to_string_lossy().into();
                trovati.push((quando(&file), titolo, file));
            } else if !immagini(&nome).is_empty() {
                let titolo = nome
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into();
                trovati.push((quando(&nome), titolo, nome));
            }
        }
    }
    trovati.sort_by(|a, b| b.0.cmp(&a.0));
    trovati
        .into_iter()
        .take(QUANTI)
        .map(|(_, titolo, percorso)| {
            // `cartella\<sito>\<nome>\file` oppure, per le immagini sciolte, `cartella\<sito>\<nome>`.
            let nome = if percorso.is_dir() {
                Some(percorso.as_path())
            } else {
                percorso.parent()
            };
            let sito = nome
                .and_then(Path::parent)
                .and_then(Path::file_name)
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let icona = siti()
                .iter()
                .find(|s| s.nome().eq_ignore_ascii_case(&sito))
                .and_then(|s| icona_del_sito(*s));
            Fumetto {
                copertina: copertina(&percorso),
                titolo,
                percorso,
                sito,
                icona,
            }
        })
        .collect()
}
