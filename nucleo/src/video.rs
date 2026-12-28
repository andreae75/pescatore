//! I pezzi di un video: si decifrano uno per uno e alla fine si uniscono.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Command;

use aes::cipher::{BlockDecryptMut, KeyIvInit, block_padding::Pkcs7};
use anyhow::{Context, Result, anyhow, bail};
use regex::Regex;

use crate::sito::{Immagine, Origine};
use crate::web::Web;

/// Un pezzo HLS cifrato AES-128-CBC, in chiaro.
pub fn decifra(mut byte: Vec<u8>, chiave: &[u8; 16], iv: &[u8; 16]) -> Result<Vec<u8>> {
    let n = cbc::Decryptor::<aes::Aes128>::new(chiave.into(), iv.into())
        .decrypt_padded_mut::<Pkcs7>(&mut byte)
        .map_err(|_| anyhow!("pezzo del video che non si decifra"))?
        .len();
    byte.truncate(n);
    Ok(byte)
}

/// Unisce i pezzi in `<nome>.mp4` con ffmpeg; se non c'è, resta `<nome>.ts`, che si vede lo stesso.
pub fn unisci(pezzi: &[PathBuf], cartella: &Path, nome: &str) -> Result<PathBuf> {
    let parte = cartella.join(format!("{nome}.ts.parte"));
    let mut tutto =
        File::create(&parte).with_context(|| format!("creazione di {}", parte.display()))?;
    for p in pezzi {
        std::io::copy(&mut File::open(p)?, &mut tutto)?;
    }
    drop(tutto);
    let mp4 = cartella.join(format!("{nome}.mp4"));
    let mp4_parte = cartella.join(format!("{nome}.parte.mp4"));
    let mut ffmpeg = Command::new("ffmpeg");
    ffmpeg
        .args(["-v", "error", "-y", "-f", "mpegts", "-i"])
        .arg(&parte)
        .args(["-c", "copy", "-movflags", "+faststart"])
        .arg(&mp4_parte);
    // Senza finestra nera sopra Pescatore.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut ffmpeg, 0x0800_0000);
    if ffmpeg.status().is_ok_and(|s| s.success()) {
        std::fs::rename(&mp4_parte, &mp4)?;
        std::fs::remove_file(&parte)?;
        return Ok(mp4);
    }
    let _ = std::fs::remove_file(&mp4_parte);
    let ts = cartella.join(format!("{nome}.ts"));
    std::fs::rename(&parte, &ts)?;
    Ok(ts)
}

/// I pezzi del video di un elenco principale HLS, alla qualità più alta che il server dà:
/// se l'elenco di una qualità non si legge (un 403, una pagina d'errore), si scende alla successiva.
pub fn hls(web: &Web, elenco: &str, referer: &str, stato: &dyn Fn(&str)) -> Result<Vec<Immagine>> {
    let master = web.html(elenco, referer)?;
    let qualita = qualita(&master);
    if qualita.is_empty() {
        bail!("nessuna qualità nell'elenco del video");
    }
    let mut errore = None;
    for scelta in qualita {
        let indirizzo = unisci_url(elenco, scelta)?;
        stato("Leggo l'elenco dei pezzi...");
        let testo = match web.html(&indirizzo, referer) {
            Ok(t) if t.trim_start().starts_with("#EXTM3U") => t,
            Ok(_) => {
                errore = Some(anyhow!("l'elenco {indirizzo} non è un elenco di pezzi"));
                continue;
            }
            Err(e) => {
                errore = Some(e);
                continue;
            }
        };
        return pezzi(&testo, &indirizzo, referer, |chiave| {
            web.byte(chiave, referer)?
                .try_into()
                .map_err(|_| anyhow!("la chiave del video non è di 16 byte"))
        });
    }
    Err(errore.unwrap_or_else(|| anyhow!("nessuna qualità del video si legge")))
}

/// Le righe dopo gli `#EXT-X-STREAM-INF`, dalla banda più alta alla più bassa.
fn qualita(master: &str) -> Vec<&str> {
    let Ok(banda) = Regex::new(r"BANDWIDTH=(\d+)") else {
        return Vec::new();
    };
    let righe: Vec<&str> = master.lines().map(str::trim).collect();
    let mut scelte: Vec<(u64, &str)> = righe
        .windows(2)
        .filter(|r| r[0].starts_with("#EXT-X-STREAM-INF"))
        .map(|r| {
            let b = banda
                .captures(r[0])
                .and_then(|c| c[1].parse().ok())
                .unwrap_or(0);
            (b, r[1])
        })
        .collect();
    scelte.sort_by_key(|a| std::cmp::Reverse(a.0));
    scelte.into_iter().map(|(_, r)| r).collect()
}

fn unisci_url(base: &str, relativo: &str) -> Result<String> {
    Ok(url::Url::parse(base)?.join(relativo)?.into())
}

/// I pezzi di un elenco HLS, ognuno con la sua chiave e il suo vettore iniziale.
fn pezzi(
    elenco: &str,
    base: &str,
    referer: &str,
    mut chiave: impl FnMut(&str) -> Result<[u8; 16]>,
) -> Result<Vec<Immagine>> {
    let uri = Regex::new(r#"URI="([^"]+)""#)?;
    let iv = Regex::new(r"IV=0[xX]([0-9a-fA-F]{32})")?;
    let mut numero: u128 = 0;
    // La chiave in uso e il suo IV; senza IV scritto vale il numero del pezzo.
    let mut cifra: Option<([u8; 16], Option<[u8; 16]>)> = None;
    let mut trovati = Vec::new();
    for riga in elenco.lines().map(str::trim) {
        if let Some(n) = riga.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            numero = n.parse()?;
        } else if riga.starts_with("#EXT-X-KEY:") {
            cifra = if riga.contains("METHOD=NONE") {
                None
            } else if riga.contains("METHOD=AES-128") {
                let dove = uri.captures(riga).context("chiave senza indirizzo")?;
                let fisso = match iv.captures(riga) {
                    Some(c) => Some(u128::from_str_radix(&c[1], 16)?.to_be_bytes()),
                    None => None,
                };
                Some((chiave(&unisci_url(base, &dove[1])?)?, fisso))
            } else {
                bail!("il video è protetto in un modo che non so leggere");
            };
        } else if !riga.is_empty() && !riga.starts_with('#') {
            let url = unisci_url(base, riga)?;
            trovati.push(Immagine {
                nome: Some(format!("{:05}.ts", trovati.len() + 1)),
                origine: match cifra {
                    Some((chiave, fisso)) => Origine::Cifrato {
                        url,
                        chiave,
                        iv: fisso.unwrap_or_else(|| numero.to_be_bytes()),
                    },
                    None => Origine::Url(url),
                },
                referer: referer.to_string(),
            });
            numero += 1;
        }
    }
    Ok(trovati)
}

#[cfg(test)]
mod test {
    use aes::cipher::BlockEncryptMut;

    use super::*;

    #[test]
    fn decifra_un_pezzo() {
        let (k, iv) = ([1; 16], [2; 16]);
        let testo = b"un pezzo di video";
        let mut posto = [0u8; 32];
        let cifrato = cbc::Encryptor::<aes::Aes128>::new(&k.into(), &iv.into())
            .encrypt_padded_b2b_mut::<Pkcs7>(testo, &mut posto)
            .unwrap()
            .to_vec();
        assert_eq!(decifra(cifrato, &k, &iv).unwrap(), testo);
    }

    #[test]
    fn sceglie_la_qualita_e_numera_i_pezzi() {
        let master = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=100\nbasso.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=900\nalto.m3u8\n";
        assert_eq!(qualita(master), ["alto.m3u8", "basso.m3u8"]);
        let elenco = "#EXTM3U\n#EXT-X-MEDIA-SEQUENCE:7\n#EXT-X-KEY:METHOD=AES-128,URI=\"/k\"\nuno.jpg\ndue.css\n";
        let p = pezzi(elenco, "https://a/v/x.m3u8", "https://a/", |u| {
            assert_eq!(u, "https://a/k");
            Ok([3; 16])
        })
        .unwrap();
        assert_eq!(p.len(), 2);
        let Origine::Cifrato { url, iv, .. } = &p[1].origine else {
            panic!("non cifrato");
        };
        assert_eq!(url, "https://a/v/due.css");
        assert_eq!(*iv, 8u128.to_be_bytes());
    }
}
