//! japanworldporn.com: un video in HLS, a pezzi cifrati AES-128 con la chiave servita dal sito.
//! L'indirizzo del flusso sta nella pagina, coperto da uno XOR.

use std::time::Duration;

use anyhow::{Context, Result};
use base64::Engine;
use regex::Regex;
use scraper::{ElementRef, Html, Selector};

use crate::scheda::Scheda;
use crate::sito::{Galleria, Sito, pulisci};
use crate::video;
use crate::web::Web;

pub struct JapanWorldPorn;

const SITO: &str = "https://www.japanworldporn.com/";

impl Sito for JapanWorldPorn {
    fn nome(&self) -> &'static str {
        "japanworldporn"
    }

    fn indirizzo(&self) -> &'static str {
        SITO
    }

    fn cosa_scarica(&self) -> &'static str {
        "Un video, alla qualità più alta"
    }

    fn esempio(&self) -> &'static str {
        "https://www.japanworldporn.com/video/1/titolo"
    }

    fn riconosce(&self, url: &str) -> bool {
        Regex::new(r"^https?://(www\.)?japanworldporn\.com/video/\d+")
            .unwrap()
            .is_match(url)
    }

    fn galleria(&self, web: &Web, url: &str, stato: &dyn Fn(&str)) -> Result<Galleria> {
        stato("Leggo la pagina del video...");
        let pagina = web.html(url, SITO)?;
        let elenco = flusso(&pagina)?;
        let pezzi = video::hls(web, &elenco, SITO, stato)?;
        Ok(Galleria {
            titolo: titolo(&pagina).unwrap_or_else(|| self.nome_cartella(url)),
            immagini: pezzi,
        })
    }

    fn video(&self) -> bool {
        true
    }

    fn scheda(&self, web: &Web, url: &str) -> Result<Option<Scheda>> {
        let pagina = web.html(url, SITO)?;
        let mut scheda = dati(&pagina);
        scheda.titolo = titolo(&pagina).unwrap_or_else(|| self.nome_cartella(url));
        Ok(Some(scheda))
    }

    fn pausa(&self) -> Duration {
        Duration::from_millis(100)
    }
}

/// Il riquadro dei dati, le categorie, la trama e la copertina.
fn dati(pagina: &str) -> Scheda {
    let documento = Html::parse_document(pagina);
    let tutti = |regola: &str| -> Vec<ElementRef> {
        Selector::parse(regola).map_or(Vec::new(), |s| documento.select(&s).collect())
    };
    let pulito = |e: ElementRef| {
        e.text()
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let mut scheda = Scheda::default();
    if let Some(codice) = tutti(".meta-code").first() {
        let codice = pulito(*codice).trim_matches(['[', ']']).to_string();
        scheda.dati.push(("Codice".into(), codice));
    }
    let (voce, valore) = (
        Selector::parse(".meta-label"),
        Selector::parse(".meta-tag, .meta-value"),
    );
    if let (Ok(voce), Ok(valore)) = (voce, valore) {
        for riga in tutti(".video-meta-row") {
            let Some(nome) = riga.select(&voce).next().map(pulito) else {
                continue;
            };
            let valori: Vec<_> = riga.select(&valore).map(pulito).collect();
            if !valori.is_empty() {
                let nome = nome.trim_end_matches(':').to_string();
                scheda.dati.push((nome, valori.join(", ")));
            }
        }
    }
    scheda.categorie = tutti(".category-tag").into_iter().map(pulito).collect();
    scheda.trama = tutti(".video-description p")
        .into_iter()
        .map(pulito)
        .collect::<Vec<_>>()
        .join(" ");
    scheda.copertina = tutti(r#"meta[property="og:image"]"#)
        .first()
        .and_then(|m| m.value().attr("content"))
        .map(str::to_string);
    scheda
}

/// L'indirizzo dell'elenco principale, tolto lo XOR con cui la pagina lo copre.
fn flusso(pagina: &str) -> Result<String> {
    let chiave = Regex::new(r"_k\s*=\s*\[([0-9,\s]+)\]")?
        .captures(pagina)
        .context("nella pagina non c'è il video")?[1]
        .split(',')
        .map(|n| n.trim().parse::<u8>())
        .collect::<Result<Vec<_>, _>>()?;
    let coperto = Regex::new(r#"hlsUrl\s*=\s*_xd\("([^"]+)""#)?
        .captures(pagina)
        .context("nella pagina non c'è il video")?[1]
        .replace("\\/", "/");
    let byte = base64::engine::general_purpose::STANDARD.decode(coperto)?;
    let chiaro = byte
        .iter()
        .zip(chiave.iter().cycle())
        .map(|(b, k)| b ^ k)
        .collect();
    Ok(String::from_utf8(chiaro)?)
}

fn titolo(pagina: &str) -> Option<String> {
    let intero = Regex::new(r"<title>([^<]+)</title>")
        .ok()?
        .captures(pagina)?[1]
        .trim()
        .to_string();
    let senza = intero.strip_prefix("JapanWorldPorn - ").unwrap_or(&intero);
    Some(pulisci(
        senza.strip_suffix(" - JAV Sub ITA").unwrap_or(senza),
    ))
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn legge_i_dati_della_pagina() {
        let s = dati(
            r#"<meta property="og:image" content="https://a/c.jpg">
<span class="meta-code">[AB-1]</span>
<div class="video-meta-row"><span class="meta-label">Attrici:</span><a class="meta-tag">Uno</a><a class="meta-tag">Due</a></div>
<a class="category-tag"> Prima </a><div class="video-description"><p>La  trama.</p></div>"#,
        );
        assert_eq!(s.dati[0], ("Codice".into(), "AB-1".into()));
        assert_eq!(s.dati[1], ("Attrici".into(), "Uno, Due".into()));
        assert_eq!(s.categorie, ["Prima"]);
        assert_eq!(s.trama, "La trama.");
        assert_eq!(s.copertina.as_deref(), Some("https://a/c.jpg"));
    }

    #[test]
    fn scopre_l_indirizzo_del_video() {
        // "https://a/b.m3u8" in XOR con la chiave [1, 2].
        let chiaro = "https://a/b.m3u8";
        let coperto: Vec<u8> = chiaro
            .bytes()
            .zip([1u8, 2].iter().cycle())
            .map(|(b, k)| b ^ k)
            .collect();
        let testo = base64::engine::general_purpose::STANDARD
            .encode(coperto)
            .replace('/', "\\/");
        let pagina = format!(r#"var _k=[1,2]; var hlsUrl = _xd("{testo}", _k);"#);
        assert_eq!(flusso(&pagina).unwrap(), chiaro);
    }
}
