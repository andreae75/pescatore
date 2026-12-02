//! hentaifox: l'elenco delle pagine è dentro la pagina della galleria, l'indirizzo dei file
//! si ricava dalla prima pagina del lettore.

use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use regex::Regex;
use scraper::{Html, Selector};

use crate::sito::{Galleria, Immagine, Origine, Sito};
use crate::web::Web;

pub struct HentaiFox;

fn id_da_url(url: &str) -> Option<String> {
    let r = Regex::new(r"/(?:gallery|g)/(\d+)").ok()?;
    Some(r.captures(url)?[1].to_string())
}

fn estensione(formato: &str) -> &'static str {
    match formato {
        "p" => ".png",
        "w" => ".webp",
        "g" => ".gif",
        _ => ".jpg",
    }
}

/// Titolo e formato di ogni pagina (numero, lettera) dalla pagina della galleria.
fn leggi_galleria(html: &str, id: &str) -> Result<(String, Vec<(u32, String)>)> {
    let documento = Html::parse_document(html);
    let titolo = Selector::parse("h1").map_err(|e| anyhow!("{e}"))?;
    let titolo = documento
        .select(&titolo)
        .next()
        .map(|h| h.text().collect::<String>().trim().to_string())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| format!("hentaifox-{id}"));
    let r = Regex::new(r"var\s+g_th\s*=\s*\$\.parseJSON\('(\{.*?\})'\)")?;
    let json = r
        .captures(html)
        .context("non trovo l'elenco delle pagine (g_th) nella galleria")?;
    let pagine: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&json[1])?;
    let mut elenco: Vec<(u32, String)> = pagine
        .iter()
        .filter_map(|(n, v)| {
            let formato = v.as_str()?.split(',').next()?.to_string();
            Some((n.parse().ok()?, formato))
        })
        .collect();
    elenco.sort();
    Ok((titolo, elenco))
}

/// La cartella dei file, dall'immagine della prima pagina del lettore.
fn cartella_file(html: &str) -> Result<String> {
    let documento = Html::parse_document(html);
    let img = Selector::parse("img#gimg").map_err(|e| anyhow!("{e}"))?;
    let src = documento
        .select(&img)
        .next()
        .and_then(|i| i.value().attr("data-src"))
        .context("non trovo l'immagine #gimg nella prima pagina del lettore")?;
    let (base, _) = src
        .rsplit_once('/')
        .context("indirizzo dell'immagine strano")?;
    Ok(format!("{base}/"))
}

impl Sito for HentaiFox {
    fn nome(&self) -> &'static str {
        "hentaifox"
    }

    fn indirizzo(&self) -> &'static str {
        "https://hentaifox.com/"
    }

    fn cosa_scarica(&self) -> &'static str {
        "Una galleria"
    }

    fn esempio(&self) -> &'static str {
        "https://hentaifox.com/gallery/12345/"
    }

    fn riconosce(&self, url: &str) -> bool {
        url.contains("hentaifox.com") && id_da_url(url).is_some()
    }

    fn galleria(&self, web: &Web, url: &str, stato: &dyn Fn(&str)) -> Result<Galleria> {
        let id = id_da_url(url).context("non trovo il numero della galleria")?;
        stato("Leggo la galleria…");
        let (titolo, pagine) = leggi_galleria(
            &web.html(&format!("https://hentaifox.com/gallery/{id}/"), "")?,
            &id,
        )?;
        let primo = format!("https://hentaifox.com/g/{id}/1/");
        let base = cartella_file(&web.html(&primo, "")?)?;
        let immagini = pagine
            .into_iter()
            .map(|(n, formato)| {
                let ext = estensione(&formato);
                Immagine {
                    nome: Some(format!("{n:04}{ext}")),
                    origine: Origine::Url(format!("{base}{n}{ext}")),
                    referer: primo.clone(),
                }
            })
            .collect();
        Ok(Galleria { titolo, immagini })
    }

    fn nome_cartella(&self, url: &str) -> String {
        id_da_url(url).unwrap_or_else(|| "senza-nome".into())
    }

    fn pausa(&self) -> Duration {
        Duration::from_millis(500)
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn legge_gli_indirizzi() {
        assert_eq!(
            id_da_url("https://hentaifox.com/gallery/101378/").as_deref(),
            Some("101378")
        );
        assert_eq!(
            id_da_url("https://hentaifox.com/g/101378/1/").as_deref(),
            Some("101378")
        );
    }

    #[test]
    fn legge_la_galleria() {
        let html = r#"<html><h1>Un titolo</h1><script>
            var g_th = $.parseJSON('{"2":"p,10,10","1":"j,10,10","3":"w,1,1"}');
        </script></html>"#;
        let (titolo, pagine) = leggi_galleria(html, "9").unwrap();
        assert_eq!(titolo, "Un titolo");
        assert_eq!(pagine, [(1, "j".into()), (2, "p".into()), (3, "w".into())]);
        assert_eq!(estensione("w"), ".webp");
    }

    #[test]
    fn trova_la_cartella_dei_file() {
        let html = r#"<img id="gimg" data-src="https://i2.hentaifox.com/004/2322061/1.jpg">"#;
        assert_eq!(
            cartella_file(html).unwrap(),
            "https://i2.hentaifox.com/004/2322061/"
        );
    }
}
