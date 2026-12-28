//! nJAVTV: un video in HLS. L'indirizzo dell'elenco sta nella pagina, chiuso in un «JS Packer».

use std::time::Duration;

use anyhow::{Result, bail};
use regex::Regex;

use crate::siti::packer;
use crate::sito::{Galleria, Sito};
use crate::video;
use crate::web::Web;

pub struct NJAVTV;

const SITO: &str = "https://njavtv.com/";

impl Sito for NJAVTV {
    fn nome(&self) -> &'static str {
        "nJAVTV"
    }

    fn indirizzo(&self) -> &'static str {
        SITO
    }

    fn cosa_scarica(&self) -> &'static str {
        "Un video, alla qualità più alta che il sito dà"
    }

    fn esempio(&self) -> &'static str {
        "https://njavtv.com/dm85/en/pacopacomama-050626_100"
    }

    fn riconosce(&self, url: &str) -> bool {
        let re = Regex::new(r"^https?://(www\.)?njavtv\.com/").unwrap();
        re.is_match(url)
    }

    fn galleria(&self, web: &Web, url: &str, stato: &dyn Fn(&str)) -> Result<Galleria> {
        stato("Leggo la pagina del video...");
        let pagina = web.html(url, SITO)?;
        let elenco = elenco(&pagina)?;
        let pezzi = video::hls(web, &elenco, SITO, stato)?;
        Ok(Galleria {
            titolo: self.nome_cartella(url),
            immagini: pezzi,
        })
    }

    fn video(&self) -> bool {
        true
    }

    fn nome_cartella(&self, url: &str) -> String {
        let r = Regex::new(r"/[a-z0-9_-]+$").unwrap();
        r.find(url)
            .map(|m| m.as_str().trim_start_matches('/').to_string())
            .unwrap_or_else(|| "senza-nome".into())
    }

    fn pausa(&self) -> Duration {
        Duration::from_millis(100)
    }

    fn tentativi(&self) -> u32 {
        3
    }

    fn attesa(&self, _tentativo: u32) -> Duration {
        Duration::from_secs(5)
    }
}

/// L'indirizzo dell'elenco principale del video (`source='...playlist.m3u8'`), che sta dentro
/// uno dei pacchetti della pagina. Senza, il primo elenco `.m3u8` che si trova.
fn elenco(pagina: &str) -> Result<String> {
    let assegnato = Regex::new(r"(\w+)\s*=\s*'(https?://[^']+\.m3u8)'")?;
    let mut trovati: Vec<(String, String)> = Vec::new();
    for aperto in packer::apri_tutti(pagina) {
        for c in assegnato.captures_iter(&aperto) {
            trovati.push((c[1].to_string(), c[2].to_string()));
        }
    }
    let scelto = trovati
        .iter()
        .find(|(nome, _)| nome == "source")
        .or_else(|| {
            trovati
                .iter()
                .find(|(_, url)| url.ends_with("/playlist.m3u8"))
        })
        .or_else(|| trovati.first());
    match scelto {
        Some((_, url)) => Ok(url.clone()),
        None => bail!("nella pagina non c'è l'indirizzo del video"),
    }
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
    fn trova_l_elenco_nella_pagina_salvata() {
        assert_eq!(
            elenco(include_str!("prove/njavtv.html")).unwrap(),
            "https://c.surrit.com/068603c1-e228-4412-af89-f1edb215e8f9/playlist.m3u8"
        );
        assert!(elenco("<html>niente</html>").is_err());
    }

    /// Va in rete: legge la pagina e gli elenchi del video, nessun pezzo.
    /// `cargo test -p pescatore-nucleo -- --ignored pagina_vera`
    #[test]
    #[ignore]
    fn pagina_vera() {
        let web = Web::nuovo(None);
        let g = NJAVTV.galleria(&web, NJAVTV.esempio(), &|_| {}).unwrap();
        assert!(!g.immagini.is_empty());
        let crate::sito::Origine::Url(primo) = &g.immagini[0].origine else {
            panic!("pezzo cifrato");
        };
        eprintln!("{} pezzi, il primo è {primo}", g.immagini.len());
    }

    #[test]
    fn nome_cartella_estrae_id() {
        assert_eq!(
            NJAVTV.nome_cartella("https://njavtv.com/dm85/en/pacopacomama-050626_100"),
            "pacopacomama-050626_100"
        );
        assert_eq!(
            NJAVTV.nome_cartella("https://njavtv.com/en/fns-289"),
            "fns-289"
        );
    }
}
