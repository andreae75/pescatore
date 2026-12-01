//! Lo scarico di una galleria: dal titolo al file finale (cartella o CBR).

use std::cell::RefCell;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};

use crate::impostazioni::Impostazioni;
use crate::sito::{Formato, Origine, Sito, pulisci, trova};
use crate::web::Web;

#[derive(Debug, PartialEq, Eq)]
pub enum Esito {
    Scaricata,
    /// C'era già: si riprende da dove si era arrivati.
    Saltata,
    Fallita(String),
}

pub enum Evento {
    Stato(String),
    Titolo {
        titolo: String,
        totale: usize,
    },
    Immagine {
        indice: usize,
        nome: String,
        esito: Esito,
    },
    Impacchetto,
}

pub struct Risultato {
    /// La cartella, o il file .cbr.
    pub destinazione: PathBuf,
    pub scaricate: usize,
    pub saltate: usize,
    pub fallite: usize,
    pub impacchettato: bool,
}

/// Il nome del file in fondo a un indirizzo, senza `?…` né `#…`.
fn file_da_url(url: &str) -> String {
    let senza = url.split(['?', '#']).next().unwrap_or(url);
    senza
        .rsplit('/')
        .next()
        .filter(|n| !n.is_empty())
        .unwrap_or("immagine")
        .to_string()
}

/// Dorme a pezzi, per accorgersi subito di una richiesta di annullare.
fn dormi(durata: Duration, annulla: &AtomicBool) {
    let fine = Instant::now() + durata;
    while Instant::now() < fine && !annulla.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(100).min(fine - Instant::now()));
    }
}

fn controlla(annulla: &AtomicBool) -> Result<()> {
    if annulla.load(Ordering::Relaxed) {
        bail!("annullato");
    }
    Ok(())
}

/// Un file .cbr (uno zip, come negli script originali) con le immagini della cartella.
fn impacchetta(cartella: &Path, cbr: &Path) -> Result<()> {
    let mut file: Vec<PathBuf> = std::fs::read_dir(cartella)?
        .filter_map(Result::ok)
        .map(|v| v.path())
        .filter(|p| p.is_file())
        .collect();
    file.sort();
    let parte = cbr.with_extension("cbr.parte");
    {
        let mut zip = zip::ZipWriter::new(File::create(&parte)?);
        let opzioni = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for f in &file {
            let nome = f
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| anyhow!("nome strano"))?;
            zip.start_file(nome, opzioni)?;
            std::io::copy(&mut File::open(f)?, &mut zip)?;
        }
        zip.finish()?;
    }
    std::fs::rename(&parte, cbr)?;
    Ok(())
}

/// Scarica la galleria all'indirizzo `url`.
pub fn scarica(
    url: &str,
    imp: &Impostazioni,
    annulla: &AtomicBool,
    evento: &mut dyn FnMut(Evento),
) -> Result<Risultato> {
    let sito = trova(url).ok_or_else(|| anyhow!("non so leggere questo indirizzo"))?;
    scarica_da(sito, url, imp, annulla, evento)
}

pub fn scarica_da(
    sito: &dyn Sito,
    url: &str,
    imp: &Impostazioni,
    annulla: &AtomicBool,
    evento: &mut dyn FnMut(Evento),
) -> Result<Risultato> {
    let web = Web::nuovo(sito.cookie().and_then(|c| imp.cookie(c)));
    let evento = RefCell::new(evento);
    let manda = |e: Evento| (evento.borrow_mut())(e);

    let galleria = sito.galleria(&web, url, &|m| manda(Evento::Stato(m.to_string())))?;
    let totale = galleria.immagini.len();
    if totale == 0 {
        bail!("nessuna immagine trovata");
    }
    manda(Evento::Titolo {
        titolo: galleria.titolo.clone(),
        totale,
    });

    let titolo = pulisci(&galleria.titolo);
    let cartella = imp.cartella.join(&titolo);
    std::fs::create_dir_all(&cartella)?;

    let (mut scaricate, mut saltate, mut fallite) = (0, 0, 0);
    for (i, immagine) in galleria.immagini.iter().enumerate() {
        controlla(annulla)?;
        let indice = i + 1;
        let mut nome_mostrato = format!("{indice:04}");
        let mut esito = Esito::Fallita("nessun tentativo".into());
        for tentativo in 1..=sito.tentativi().max(1) {
            let provato = (|| -> Result<Esito> {
                let indirizzo = match &immagine.origine {
                    Origine::Url(u) => u.clone(),
                    Origine::Pagina(p) => sito.risolvi(&web, p)?,
                };
                let nome = match &immagine.nome {
                    Some(n) => pulisci(n),
                    None => format!("{indice:04}_{}", pulisci(&file_da_url(&indirizzo))),
                };
                nome_mostrato.clone_from(&nome);
                let dest = cartella.join(&nome);
                if dest.exists() {
                    return Ok(Esito::Saltata);
                }
                web.scarica(&indirizzo, &dest, &immagine.referer, sito.solo_immagini())?;
                Ok(Esito::Scaricata)
            })();
            match provato {
                Ok(e) => {
                    esito = e;
                    break;
                }
                Err(e) if tentativo < sito.tentativi() => {
                    manda(Evento::Stato(format!(
                        "{indice}/{totale}: tentativo {tentativo} fallito ({e:#}), riprovo"
                    )));
                    dormi(sito.attesa(tentativo), annulla);
                    controlla(annulla)?;
                }
                Err(e) => esito = Esito::Fallita(format!("{e:#}")),
            }
        }
        match esito {
            Esito::Scaricata => scaricate += 1,
            Esito::Saltata => saltate += 1,
            Esito::Fallita(_) => fallite += 1,
        }
        manda(Evento::Immagine {
            indice,
            nome: nome_mostrato,
            esito,
        });
        if indice < totale {
            dormi(sito.pausa(), annulla);
        }
    }

    let formato = imp.formato.unwrap_or_else(|| sito.formato());
    // Con immagini mancanti la cartella resta: rilanciando si riprende da lì.
    if formato == Formato::Cbr && fallite == 0 {
        manda(Evento::Impacchetto);
        let cbr = imp.cartella.join(format!("{titolo}.cbr"));
        impacchetta(&cartella, &cbr)?;
        std::fs::remove_dir_all(&cartella)?;
        return Ok(Risultato {
            destinazione: cbr,
            scaricate,
            saltate,
            fallite,
            impacchettato: true,
        });
    }
    Ok(Risultato {
        destinazione: cartella,
        scaricate,
        saltate,
        fallite,
        impacchettato: false,
    })
}

#[cfg(test)]
mod test {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    use super::*;
    use crate::sito::{Galleria, Immagine};

    /// Un piccolo server locale: `/ok/N.png` risponde con un'immagine, il resto con 404.
    fn server() -> (String, Arc<AtomicUsize>) {
        let ascolto = TcpListener::bind("127.0.0.1:0").unwrap();
        let indirizzo = format!("http://{}", ascolto.local_addr().unwrap());
        let richieste = Arc::new(AtomicUsize::new(0));
        let conta = richieste.clone();
        std::thread::spawn(move || {
            for flusso in ascolto.incoming().flatten() {
                let mut flusso = flusso;
                let mut buf = [0u8; 2048];
                let n = flusso.read(&mut buf).unwrap_or(0);
                let testo = String::from_utf8_lossy(&buf[..n]).to_string();
                let percorso = testo.split_whitespace().nth(1).unwrap_or("/").to_string();
                conta.fetch_add(1, Ordering::SeqCst);
                let risposta = if percorso.starts_with("/ok/") {
                    let corpo = format!("immagine {percorso}");
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{corpo}",
                        corpo.len()
                    )
                } else if percorso.starts_with("/testo/") {
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 2\r\nConnection: close\r\n\r\nno".into()
                } else {
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .into()
                };
                let _ = flusso.write_all(risposta.as_bytes());
            }
        });
        (indirizzo, richieste)
    }

    struct Finto {
        base: String,
        percorsi: Vec<&'static str>,
        formato: Formato,
    }

    impl Sito for Finto {
        fn nome(&self) -> &'static str {
            "finto"
        }
        fn riconosce(&self, _: &str) -> bool {
            true
        }
        fn galleria(&self, _: &Web, _: &str, _: &dyn Fn(&str)) -> Result<Galleria> {
            Ok(Galleria {
                titolo: "Una: galleria?".into(),
                immagini: self
                    .percorsi
                    .iter()
                    .map(|p| Immagine {
                        nome: None,
                        origine: Origine::Url(format!("{}{p}?x=1", self.base)),
                        referer: String::new(),
                    })
                    .collect(),
            })
        }
        fn formato(&self) -> Formato {
            self.formato
        }
        fn solo_immagini(&self) -> bool {
            true
        }
        fn pausa(&self) -> Duration {
            Duration::ZERO
        }
        fn tentativi(&self) -> u32 {
            2
        }
        fn attesa(&self, _: u32) -> Duration {
            Duration::ZERO
        }
    }

    fn cartella_di_prova(nome: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pescatore-test-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn imposta(nome: &str) -> Impostazioni {
        Impostazioni {
            cartella: cartella_di_prova(nome),
            ..Default::default()
        }
    }

    #[test]
    fn nomi_dagli_indirizzi() {
        assert_eq!(file_da_url("https://x.org/a/b/foto.jpg?k=1#z"), "foto.jpg");
        assert_eq!(file_da_url("https://x.org/"), "immagine");
    }

    #[test]
    fn cartella_con_ripresa() {
        let (base, richieste) = server();
        let sito = Finto {
            base,
            percorsi: vec!["/ok/a.png", "/ok/b.png"],
            formato: Formato::Cartella,
        };
        let imp = imposta("cartella");
        let mut eventi = Vec::new();
        let r = scarica_da(&sito, "x", &imp, &AtomicBool::new(false), &mut |e| {
            eventi.push(e)
        })
        .unwrap();
        assert_eq!(
            (r.scaricate, r.saltate, r.fallite, r.impacchettato),
            (2, 0, 0, false)
        );
        assert_eq!(r.destinazione, imp.cartella.join("Una_ galleria_"));
        assert!(
            r.destinazione.join("0001_a.png").is_file()
                && r.destinazione.join("0002_b.png").is_file()
        );
        assert!(matches!(eventi[0], Evento::Titolo { totale: 2, .. }));
        // Rilanciando non si riscarica nulla: i file ci sono già.
        let prima = richieste.load(Ordering::SeqCst);
        let r = scarica_da(&sito, "x", &imp, &AtomicBool::new(false), &mut |_| {}).unwrap();
        assert_eq!((r.scaricate, r.saltate), (0, 2));
        assert_eq!(richieste.load(Ordering::SeqCst), prima);
        let _ = std::fs::remove_dir_all(&imp.cartella);
    }

    #[test]
    fn cbr_e_pulizia() {
        let (base, _) = server();
        let sito = Finto {
            base,
            percorsi: vec!["/ok/a.png", "/ok/b.png"],
            formato: Formato::Cbr,
        };
        let imp = imposta("cbr");
        let r = scarica_da(&sito, "x", &imp, &AtomicBool::new(false), &mut |_| {}).unwrap();
        assert!(r.impacchettato);
        assert_eq!(r.destinazione, imp.cartella.join("Una_ galleria_.cbr"));
        assert!(
            !imp.cartella.join("Una_ galleria_").exists(),
            "la cartella temporanea va tolta"
        );
        let mut zip = zip::ZipArchive::new(File::open(&r.destinazione).unwrap()).unwrap();
        let nomi: Vec<String> = (0..zip.len())
            .map(|i| zip.by_index(i).unwrap().name().unwrap().to_string())
            .collect();
        assert_eq!(nomi, ["0001_a.png", "0002_b.png"]);
        let mut contenuto = String::new();
        zip.by_name("0001_a.png")
            .unwrap()
            .read_to_string(&mut contenuto)
            .unwrap();
        assert_eq!(contenuto, "immagine /ok/a.png?x=1");
        let _ = std::fs::remove_dir_all(&imp.cartella);
    }

    #[test]
    fn errori_senza_impacchettare() {
        let (base, _) = server();
        let sito = Finto {
            base,
            percorsi: vec!["/ok/a.png", "/manca.png", "/testo/b.png"],
            formato: Formato::Cbr,
        };
        let imp = imposta("errori");
        let mut esiti = Vec::new();
        let r = scarica_da(&sito, "x", &imp, &AtomicBool::new(false), &mut |e| {
            if let Evento::Immagine { esito, .. } = e {
                esiti.push(esito);
            }
        })
        .unwrap();
        assert_eq!((r.scaricate, r.fallite, r.impacchettato), (1, 2, false));
        assert!(matches!(esiti[1], Esito::Fallita(_)) && matches!(esiti[2], Esito::Fallita(_)));
        assert!(
            r.destinazione.is_dir(),
            "con errori la cartella resta, per riprendere"
        );
        assert!(
            !r.destinazione.join("0003_b.png").exists(),
            "una pagina non è un'immagine"
        );
        assert!(!r.destinazione.join("0003_b.png.parte").exists());
        let _ = std::fs::remove_dir_all(&imp.cartella);
    }

    #[test]
    fn annullare() {
        let (base, _) = server();
        let sito = Finto {
            base,
            percorsi: vec!["/ok/a.png", "/ok/b.png"],
            formato: Formato::Cartella,
        };
        let imp = imposta("annulla");
        let annulla = AtomicBool::new(false);
        let r = scarica_da(&sito, "x", &imp, &annulla, &mut |e| {
            if matches!(e, Evento::Immagine { indice: 1, .. }) {
                annulla.store(true, Ordering::Relaxed);
            }
        });
        assert!(r.is_err_and(|e| e.to_string() == "annullato"));
        assert!(
            imp.cartella
                .join("Una_ galleria_")
                .join("0001_a.png")
                .is_file()
        );
        assert!(
            !imp.cartella
                .join("Una_ galleria_")
                .join("0002_b.png")
                .exists()
        );
        let _ = std::fs::remove_dir_all(&imp.cartella);
    }
}
