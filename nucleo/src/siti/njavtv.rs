//! nJAVTV: video dal sito njavtv.com
//! Usa curl_cffi (Python) per estrarre gli URL CDN m3u8 dalla pagina HTML.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use anyhow::{Context, Result};
use regex::Regex;
use serde::Deserialize;

use crate::sito::{Galleria, Immagine, Origine, Sito};
use crate::web::Web;

pub struct NJAVTV;

const PYTHON_EXE: &str = r"C:\Users\andre\AppData\Local\Python\pythoncore-3.14-64\python.exe";

/// Output JSON dal comando Python: {"cdn_urls": ["url1", "url2", ...]}
#[derive(Debug, Deserialize)]
struct EstrattoCdn {
    cdn_urls: Vec<String>,
}

impl Sito for NJAVTV {
    fn nome(&self) -> &'static str {
        "nJAVTV"
    }

    fn indirizzo(&self) -> &'static str {
        "https://njavtv.com/"
    }

    fn cosa_scarica(&self) -> &'static str {
        "Un video (m3u8) da nJAVTV"
    }

    fn esempio(&self) -> &'static str {
        "https://njavtv.com/dm85/en/pacopacomama-050626_100"
    }

    fn riconosce(&self, url: &str) -> bool {
        let re = Regex::new(r"^https?://(www\.)?njavtv\.com/").unwrap();
        re.is_match(url)
    }

    fn galleria(&self, _web: &Web, url: &str, stato: &dyn Fn(&str)) -> Result<Galleria> {
        stato("Estraggo gli URL CDN da nJAVTV...");

        // Lo script Python scarica la pagina (curl_cffi bypassa Cloudflare)
        // estraendo direttamente gli URL m3u8.
        let cdn_urls = estrai_cdn(url)?;

        if cdn_urls.is_empty() {
            return Err(anyhow::anyhow!(
                "Nessun URL CDN trovato nella pagina"
            ));
        }

        // Costruisco la galleria con gli URL CDN come sorgenti video
        let titolo = self.nome_cartella(url);

        Ok(Galleria {
            titolo,
            immagini: cdn_urls
                .into_iter()
                .map(|cdn_url| Immagine {
                    nome: None,
                    origine: Origine::Url(cdn_url),
                    referer: "https://njavtv.com/".to_string(),
                })
                .collect(),
        })
    }

    fn risolvi(&self, _web: &Web, pagina: &str) -> Result<String> {
        Ok(pagina.to_string())
    }

    fn nome_cartella(&self, url: &str) -> String {
        let r = Regex::new(r"/[a-z0-9_-]+$").unwrap();
        r.find(url)
            .map(|m| m.as_str().trim_start_matches('/').to_string())
            .unwrap_or_else(|| "senza-nome".into())
    }

    fn pausa(&self) -> Duration {
        Duration::from_secs(1)
    }

    fn tentativi(&self) -> u32 {
        3
    }

    fn attesa(&self, _tentativo: u32) -> Duration {
        Duration::from_secs(5)
    }
}

/// Esegue lo script Python di estrazione CDN passando l'URL come argomento.
fn estrai_cdn(url: &str) -> Result<Vec<String>> {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let script = Path::new(manifest_dir).join("resources/njavtv_extract.py");

    let output = Command::new(PYTHON_EXE)
        .arg(&script)
        .arg(url)
        .output()
        .context("Impossibile eseguire Python")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow::anyhow!(
            "Python script fallito: {}",
            stderr.trim()
        ));
    }

    let stdout = String::from_utf8(output.stdout)
        .context("Output Python non è UTF-8 valido")?;

    let estratto: EstrattoCdn = serde_json::from_str(&stdout)
        .with_context(|| format!("JSON non valido: {}", stdout))?;

    Ok(estratto.cdn_urls)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn riconosce_url() {
        assert!(NJAVTV.riconosce("https://njavtv.com/dm85/en/pacopacomama-050626_100"));
        assert!(NJAVTV.riconosce("https://njavtv.com/en/fns-289"));
        assert!(NJAVTV.riconosce("http://www.njavtv.com/en/test"));
        assert!(!NJAVTV.riconosce("https://example.com/"));
    }

    #[test]
    fn nome_cartella_estrae_id() {
        assert_eq!(
            NJAVTV.nome_cartella("https://njavtv.com/dm85/en/pacopacomama-050626_100"),
            "pacopacomama-050626_100"
        );
        assert_eq!(NJAVTV.nome_cartella("https://njavtv.com/en/fns-289"), "fns-289");
    }
}
