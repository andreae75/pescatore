//! e-hentai / exhentai: l'indice della galleria elenca una pagina per immagine;
//! l'indirizzo del file sta dentro ognuna di quelle pagine.

use std::collections::HashSet;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use regex::Regex;
use scraper::{ElementRef, Html, Selector};

use crate::sito::{Galleria, Immagine, Origine, Sito};
use crate::web::Web;

const PAUSA: Duration = Duration::from_millis(1500);

pub struct EHentai;

fn selettore(testo: &str) -> Result<Selector> {
    Selector::parse(testo).map_err(|e| anyhow!("{e}"))
}

fn titolo(documento: &Html) -> Result<String> {
    if let Some(h1) = documento.select(&selettore("h1#gn")?).next() {
        let t = h1.text().collect::<String>().trim().to_string();
        if !t.is_empty() {
            return Ok(t);
        }
    }
    let grezzo = documento
        .select(&selettore("title")?)
        .next()
        .map(|t| t.text().collect::<String>())
        .unwrap_or_default();
    let r = Regex::new(r"(?i)\s*-\s*E-?Hentai Galleries?\s*$")?;
    let t = r.replace(grezzo.trim(), "").trim().to_string();
    Ok(if t.is_empty() { "gallery".into() } else { t })
}

/// Gli indirizzi delle pagine delle immagini in una pagina dell'indice.
fn pagine_immagine(documento: &Html) -> Result<Vec<String>> {
    Ok(documento
        .select(&selettore("div#gdt a")?)
        .filter_map(|a| a.value().attr("href"))
        .filter(|h| h.contains("/s/"))
        .map(str::to_string)
        .collect())
}

/// L'indirizzo della pagina d'indice successiva, se c'è.
fn successiva(documento: &Html) -> Result<Option<String>> {
    let con_href = |a: ElementRef| a.value().attr("href").map(str::to_string);
    if let Some(h) = documento
        .select(&selettore("a[onclick*='next']")?)
        .find_map(con_href)
    {
        return Ok(Some(h));
    }
    for a in documento.select(&selettore("a")?) {
        if a.text()
            .collect::<String>()
            .trim()
            .eq_ignore_ascii_case("next")
        {
            if let Some(h) = con_href(a) {
                return Ok(Some(h));
            }
        }
    }
    // Il vecchio indice: la cella dopo quella della pagina corrente (classe "ptds").
    let mut trovata = false;
    let link = selettore("a")?;
    for td in documento.select(&selettore("table.ptb td")?) {
        if trovata {
            if let Some(h) = td.select(&link).next().and_then(con_href) {
                return Ok(Some(h));
            }
        }
        if td.value().classes().any(|c| c == "ptds") {
            trovata = true;
        }
    }
    Ok(None)
}

fn immagine_della_pagina(html: &str) -> Result<String> {
    let documento = Html::parse_document(html);
    documento
        .select(&selettore("img#img")?)
        .next()
        .and_then(|i| i.value().attr("src"))
        .map(str::to_string)
        .ok_or_else(|| anyhow!("non trovo l'immagine nella pagina"))
}

impl Sito for EHentai {
    fn nome(&self) -> &'static str {
        "e-hentai"
    }

    fn indirizzo(&self) -> &'static str {
        "https://e-hentai.org/"
    }

    fn cosa_scarica(&self) -> &'static str {
        "Una galleria (anche exhentai, con i cookie)"
    }

    fn esempio(&self) -> &'static str {
        "https://e-hentai.org/g/123456/abcdef1234/"
    }

    fn riconosce(&self, url: &str) -> bool {
        (url.contains("e-hentai.org/g/") || url.contains("exhentai.org/g/"))
            && Regex::new(r"/g/\d+/").is_ok_and(|r| r.is_match(url))
    }

    fn galleria(&self, web: &Web, url: &str, stato: &dyn Fn(&str)) -> Result<Galleria> {
        let url = format!("{}/", url.trim_end_matches('/'));
        stato("Leggo la galleria…");
        let primo = Html::parse_document(&web.html(&url, "")?);
        let titolo = titolo(&primo)?;

        let mut pagine = Vec::new();
        let mut visti = HashSet::new();
        let mut corrente = Some((url.clone(), primo));
        while let Some((indirizzo, documento)) = corrente.take() {
            if !visti.insert(indirizzo) {
                break;
            }
            pagine.extend(pagine_immagine(&documento)?);
            stato(&format!("Cerco le immagini: {} finora", pagine.len()));
            if let Some(avanti) = successiva(&documento)? {
                if !visti.contains(&avanti) {
                    std::thread::sleep(PAUSA);
                    corrente = Some((
                        avanti.clone(),
                        Html::parse_document(&web.html(&avanti, "")?),
                    ));
                    // `visti` si riempie al giro dopo, con l'indirizzo vero della pagina.
                    visti.remove(&avanti);
                }
            }
        }
        if pagine.is_empty() {
            bail!("nessuna immagine trovata: la pagina potrebbe richiedere i cookie");
        }
        let immagini = pagine
            .into_iter()
            .map(|p| Immagine {
                nome: None,
                referer: p.clone(),
                origine: Origine::Pagina(p),
            })
            .collect();
        Ok(Galleria { titolo, immagini })
    }

    fn risolvi(&self, web: &Web, pagina: &str) -> Result<String> {
        immagine_della_pagina(&web.html(pagina, "")?)
    }

    /// `<numero>_<codice>`: il titolo sta nel nome del CBR, non nella cartella.
    fn nome_cartella(&self, url: &str) -> String {
        Regex::new(r"/g/(\d+)/([0-9a-f]+)")
            .ok()
            .and_then(|r| r.captures(url).map(|c| format!("{}_{}", &c[1], &c[2])))
            .unwrap_or_else(|| "senza-nome".into())
    }

    fn pausa(&self) -> Duration {
        PAUSA
    }

    /// Il sito limita chi scarica troppo: le attese crescono in fretta.
    fn tentativi(&self) -> u32 {
        10
    }

    fn attesa(&self, tentativo: u32) -> Duration {
        Duration::from_secs((15u64 << (tentativo - 1).min(5)).min(300))
    }

    fn cookie(&self) -> Option<&'static str> {
        Some("cookie_ehentai")
    }
}

#[cfg(test)]
mod test {
    use super::*;

    const INDICE: &str = r##"<html><head><title>Una galleria - E-Hentai Galleries</title></head><body>
        <h1 id="gn">Il titolo vero</h1>
        <div id="gdt"><a href="https://e-hentai.org/s/aaa/1-1"><img></a>
        <a href="https://e-hentai.org/s/bbb/1-2"><img></a><a href="/altro">no</a></div>
        <table class="ptb"><tr><td class="ptdd">&lt;</td><td class="ptds"><a href="#">1</a></td>
        <td><a href="https://e-hentai.org/g/1/x/?p=1">2</a></td></tr></table></body></html>"##;

    #[test]
    fn legge_l_indice() {
        let d = Html::parse_document(INDICE);
        assert_eq!(titolo(&d).unwrap(), "Il titolo vero");
        assert_eq!(
            pagine_immagine(&d).unwrap(),
            [
                "https://e-hentai.org/s/aaa/1-1",
                "https://e-hentai.org/s/bbb/1-2"
            ]
        );
        assert_eq!(
            successiva(&d).unwrap().as_deref(),
            Some("https://e-hentai.org/g/1/x/?p=1")
        );
    }

    #[test]
    fn titolo_dal_tag_title() {
        let d = Html::parse_document("<title>Solo titolo - E-Hentai Galleries</title>");
        assert_eq!(titolo(&d).unwrap(), "Solo titolo");
    }

    #[test]
    fn ultima_pagina_senza_successiva() {
        let d = Html::parse_document(
            r##"<table class="ptb"><tr><td class="ptds"><a href="#">2</a></td></tr></table>"##,
        );
        assert_eq!(successiva(&d).unwrap(), None);
    }

    #[test]
    fn immagine_nella_pagina() {
        assert_eq!(
            immagine_della_pagina(r#"<img id="img" src="https://x.hath.network/h/1.jpg">"#)
                .unwrap(),
            "https://x.hath.network/h/1.jpg"
        );
        assert!(immagine_della_pagina("<p>niente</p>").is_err());
    }

    #[test]
    fn cartella_dalla_galleria() {
        assert_eq!(
            EHentai.nome_cartella("https://e-hentai.org/g/123/abcdef0123/?p=2"),
            "123_abcdef0123"
        );
    }

    #[test]
    fn riconosce_e_attende() {
        assert!(EHentai.riconosce("https://e-hentai.org/g/123/abcdef/"));
        assert!(!EHentai.riconosce("https://e-hentai.org/"));
        assert_eq!(EHentai.attesa(1), Duration::from_secs(15));
        assert_eq!(EHentai.attesa(10), Duration::from_secs(300));
    }
}
