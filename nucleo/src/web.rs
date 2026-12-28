//! La rete: pagine, JSON e file, con le intestazioni che usano gli script originali.

use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail};

const AGENTE: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
(KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";

/// Le pagine mettono nei link lettere accentate e spazi così come sono (es. `Papà_non ti merita`);
/// il server vuole i byte UTF-8 codificati (`Pap%C3%A0`), altrimenti risponde 400.
fn codificato(url: &str) -> String {
    url::Url::parse(url).map_or_else(|_| url.to_string(), String::from)
}

pub struct Web {
    agente: ureq::Agent,
    /// Cookie per i siti che li chiedono (e-hentai). Stanno nella configurazione, mai nel codice.
    cookie: Option<String>,
}

impl Web {
    pub fn nuovo(cookie: Option<String>) -> Self {
        let agente = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(60)))
            .build()
            .into();
        Web { agente, cookie }
    }

    fn con_intestazioni<B>(
        &self,
        mut richiesta: ureq::RequestBuilder<B>,
        referer: &str,
    ) -> ureq::RequestBuilder<B> {
        richiesta = richiesta.header("User-Agent", AGENTE);
        if !referer.is_empty() {
            richiesta = richiesta.header("Referer", referer);
        }
        if let Some(cookie) = &self.cookie {
            richiesta = richiesta.header("Cookie", cookie.as_str());
        }
        richiesta
    }

    pub fn html(&self, url: &str, referer: &str) -> Result<String> {
        let mut risposta = self
            .con_intestazioni(self.agente.get(codificato(url)), referer)
            .call()
            .with_context(|| format!("richiesta a {url}"))?;
        risposta
            .body_mut()
            .read_to_string()
            .with_context(|| format!("lettura di {url}"))
    }

    /// Il contenuto di un file piccolo (chiavi e pezzi di video).
    pub fn byte(&self, url: &str, referer: &str) -> Result<Vec<u8>> {
        let mut risposta = self
            .con_intestazioni(self.agente.get(codificato(url)), referer)
            .call()
            .with_context(|| format!("richiesta a {url}"))?;
        risposta
            .body_mut()
            .with_config()
            .limit(256 * 1024 * 1024)
            .read_to_vec()
            .with_context(|| format!("lettura di {url}"))
    }

    pub fn json(&self, url: &str) -> Result<serde_json::Value> {
        serde_json::from_str(&self.html(url, "")?).with_context(|| format!("JSON di {url}"))
    }

    /// Vero se l'indirizzo risponde 200 (per cercare la pagina successiva).
    pub fn esiste(&self, url: &str) -> bool {
        self.con_intestazioni(self.agente.head(codificato(url)), "")
            .config()
            .max_redirects(0)
            .http_status_as_error(false)
            .build()
            .call()
            .is_ok_and(|r| r.status() == 200)
    }

    /// Scarica `url` in `dest`, prima in un file `.parte` così un'interruzione non lascia file a metà.
    /// Con `solo_immagini` rifiuta le risposte che non sono immagini.
    pub fn scarica(
        &self,
        url: &str,
        dest: &Path,
        referer: &str,
        solo_immagini: bool,
    ) -> Result<u64> {
        let mut risposta = self
            .con_intestazioni(
                self.agente.get(codificato(url)),
                if referer.is_empty() { url } else { referer },
            )
            .call()
            .with_context(|| format!("richiesta a {url}"))?;
        if solo_immagini {
            let tipo = risposta
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            if !tipo.starts_with("image/") {
                bail!("non è un'immagine (tipo {tipo:?}): {url}");
            }
        }
        let parte = dest.with_extension(format!(
            "{}.parte",
            dest.extension().and_then(|e| e.to_str()).unwrap_or("")
        ));
        let mut file =
            File::create(&parte).with_context(|| format!("creazione di {}", parte.display()))?;
        let mut lettore = risposta.body_mut().with_config().limit(u64::MAX).reader();
        let mut buffer = [0u8; 64 * 1024];
        let mut totale = 0u64;
        loop {
            let n = lettore
                .read(&mut buffer)
                .with_context(|| format!("lettura di {url}"))?;
            if n == 0 {
                break;
            }
            file.write_all(&buffer[..n])?;
            totale += n as u64;
        }
        drop(file);
        std::fs::rename(&parte, dest)?;
        Ok(totale)
    }
}

#[cfg(test)]
mod test {
    #[test]
    fn lettere_accentate_codificate() {
        assert_eq!(
            super::codificato("https://images.hentai-archive.com/1/Papà_non%20ti (1).jpg"),
            "https://images.hentai-archive.com/1/Pap%C3%A0_non%20ti%20(1).jpg"
        );
    }
}
