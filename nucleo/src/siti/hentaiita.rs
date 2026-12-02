//! hentai-ita.io: un capitolo è una pagina WordPress con tutte le immagini nel testo,
//! caricate in differita (`data-src`). Nessuna pagina intermedia.

use std::collections::HashSet;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use regex::Regex;
use scraper::{Html, Selector};

use crate::sito::{Galleria, Immagine, Origine, Sito};
use crate::web::Web;

pub struct HentaiIta;

fn selettore(testo: &str) -> Result<Selector> {
    Selector::parse(testo).map_err(|e| anyhow!("{e}"))
}

/// Il nome del capitolo nell'indirizzo: `…/un-aiuto-dalla-mamma-1/` → `un-aiuto-dalla-mamma-1`.
fn nome_nell_indirizzo(url: &str) -> Option<String> {
    let senza = url.split(['?', '#']).next()?;
    let resto = senza.split_once("hentai-ita.io/")?.1;
    resto.split('/').find(|p| !p.is_empty()).map(str::to_string)
}

fn titolo(documento: &Html) -> Result<String> {
    if let Some(h1) = documento.select(&selettore("h1.entry-title")?).next() {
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
    let r = Regex::new(r"(?i)\s*[-–|]\s*Io sono Hentai ita\s*$")?;
    let t = r.replace(grezzo.trim(), "").trim().to_string();
    Ok(if t.is_empty() { "hentai-ita".into() } else { t })
}

/// L'indirizzo vero di un'immagine: quello in differita se c'è, altrimenti `src`.
fn indirizzo_immagine(img: &scraper::ElementRef) -> Option<String> {
    let v = img.value();
    ["data-src", "data-lazy-src", "src"]
        .iter()
        .filter_map(|a| v.attr(a))
        .find(|u| u.starts_with("http"))
        .map(str::to_string)
}

/// Le immagini del capitolo, in ordine. Tre strade, dalla più precisa:
/// 1. i file che si chiamano come il capitolo, con un numero (`<capitolo>-01.jpg`);
/// 2. l'elenco della galleria (`sgb-data`) dentro la pagina;
/// 3. tutte le immagini del testo.
fn indirizzi(documento: &Html, nome: Option<&str>) -> Result<Vec<String>> {
    let img = selettore("img")?;
    let tutte: Vec<String> = documento
        .select(&img)
        .filter_map(|i| indirizzo_immagine(&i))
        .filter(|u| u.contains("/wp-content/uploads/"))
        .collect();

    if let Some(nome) = nome {
        let r = Regex::new(&format!(
            r"/{}-(\d+)\.(?:jpe?g|png|webp|gif)$",
            regex::escape(nome)
        ))?;
        let mut numerate: Vec<(u32, String)> = tutte
            .iter()
            .filter_map(|u| Some((r.captures(u)?[1].parse().ok()?, u.clone())))
            .collect();
        numerate.sort_by_key(|(n, _)| *n);
        numerate.dedup_by(|a, b| a.1 == b.1);
        if !numerate.is_empty() {
            return Ok(numerate.into_iter().map(|(_, u)| u).collect());
        }
    }

    let dati = selettore("script.sgb-data")?;
    for s in documento.select(&dati) {
        let Ok(json) = serde_json::from_str::<serde_json::Value>(&s.text().collect::<String>())
        else {
            continue;
        };
        let da_json: Vec<String> = json
            .get("images")
            .and_then(|i| i.as_array())
            .into_iter()
            .flatten()
            .filter_map(|i| i.get("url")?.as_str().map(str::to_string))
            .collect();
        if !da_json.is_empty() {
            return Ok(da_json);
        }
    }

    let mut visti = HashSet::new();
    Ok(tutte
        .into_iter()
        .filter(|u| visti.insert(u.clone()))
        .collect())
}

impl Sito for HentaiIta {
    fn nome(&self) -> &'static str {
        "hentai-ita"
    }

    fn indirizzo(&self) -> &'static str {
        "https://hentai-ita.io/"
    }

    fn cosa_scarica(&self) -> &'static str {
        "Un capitolo"
    }

    fn esempio(&self) -> &'static str {
        "https://hentai-ita.io/nome-del-capitolo/"
    }

    fn riconosce(&self, url: &str) -> bool {
        nome_nell_indirizzo(url).is_some()
    }

    fn galleria(&self, web: &Web, url: &str, stato: &dyn Fn(&str)) -> Result<Galleria> {
        stato("Leggo la pagina…");
        let documento = Html::parse_document(&web.html(url, "")?);
        let nome = nome_nell_indirizzo(url);
        let elenco = indirizzi(&documento, nome.as_deref()).context("lettura delle immagini")?;
        if elenco.is_empty() {
            bail!("nessuna immagine trovata nella pagina");
        }
        Ok(Galleria {
            titolo: titolo(&documento)?,
            immagini: elenco
                .into_iter()
                .map(|u| Immagine {
                    nome: None,
                    origine: Origine::Url(u),
                    referer: url.to_string(),
                })
                .collect(),
        })
    }

    /// Il nome del capitolo nell'indirizzo: `un-aiuto-dalla-mamma-1`.
    fn nome_cartella(&self, url: &str) -> String {
        nome_nell_indirizzo(url).unwrap_or_else(|| "senza-nome".into())
    }

    fn solo_immagini(&self) -> bool {
        true
    }

    fn pausa(&self) -> Duration {
        Duration::from_millis(500)
    }
}

#[cfg(test)]
mod test {
    use super::*;

    const CARTELLA: &str = "https://hentai-ita.io/wp-content/uploads/2026/11";

    fn pagina() -> String {
        format!(
            r#"<html><head><title>Un capitolo 1 - Io sono Hentai ita</title></head><body>
            <h1 class="entry-title">Un capitolo 1</h1>
            <div class="wpb_text_column">
              <p><img data-src="{CARTELLA}/un-capitolo-1-02.jpg" src="data:image/gif;base64,AAAA"></p>
              <p><img data-src="{CARTELLA}/un-capitolo-1-01.jpg" src="data:image/gif;base64,AAAA"></p>
              <p><img data-src="{CARTELLA}/un-capitolo-1-10.png"></p>
              <p><img src="{CARTELLA}/un-capitolo-1-02.jpg"></p>
            </div>
            <aside><img data-src="{CARTELLA}/hentai-ita-sidebar-1.jpg">
            <img data-src="https://hentai-ita.io/wp-content/uploads/2026/03/sign-gp.jpg"></aside>
            </body></html>"#
        )
    }

    #[test]
    fn nome_dall_indirizzo() {
        assert_eq!(
            nome_nell_indirizzo("https://hentai-ita.io/un-aiuto-dalla-mamma-1/").as_deref(),
            Some("un-aiuto-dalla-mamma-1")
        );
        assert_eq!(
            nome_nell_indirizzo("https://hentai-ita.io/un-capitolo-1/?x=1#a").as_deref(),
            Some("un-capitolo-1")
        );
        assert!(nome_nell_indirizzo("https://hentai-ita.io/").is_none());
        assert!(nome_nell_indirizzo("https://example.com/a/").is_none());
    }

    #[test]
    fn cartella_dal_capitolo() {
        assert_eq!(
            HentaiIta.nome_cartella("https://hentai-ita.io/un-aiuto-dalla-mamma-1/"),
            "un-aiuto-dalla-mamma-1"
        );
    }

    #[test]
    fn immagini_in_ordine_senza_il_resto() {
        let d = Html::parse_document(&pagina());
        assert_eq!(titolo(&d).unwrap(), "Un capitolo 1");
        assert_eq!(
            indirizzi(&d, Some("un-capitolo-1")).unwrap(),
            [
                format!("{CARTELLA}/un-capitolo-1-01.jpg"),
                format!("{CARTELLA}/un-capitolo-1-02.jpg"),
                format!("{CARTELLA}/un-capitolo-1-10.png"),
            ]
        );
    }

    #[test]
    fn titolo_dal_tag_title() {
        let d = Html::parse_document("<title>Solo titolo - Io sono Hentai ita</title>");
        assert_eq!(titolo(&d).unwrap(), "Solo titolo");
    }

    #[test]
    fn ripiego_sull_elenco_della_galleria() {
        let html = format!(
            r#"<script type="application/json" class="sgb-data">{{"images":[
                {{"url":"{CARTELLA}/a.jpg"}},{{"url":"{CARTELLA}/b.jpg"}}]}}</script>"#
        );
        let d = Html::parse_document(&html);
        assert_eq!(
            indirizzi(&d, Some("nome-che-non-c-e")).unwrap(),
            [format!("{CARTELLA}/a.jpg"), format!("{CARTELLA}/b.jpg")]
        );
    }

    #[test]
    fn ripiego_su_tutte_le_immagini() {
        let html = format!(
            r#"<div><img data-src="{CARTELLA}/x.jpg"><img data-src="{CARTELLA}/x.jpg">
               <img data-src="{CARTELLA}/y.jpg"><img src="https://altro.it/z.jpg"></div>"#
        );
        let d = Html::parse_document(&html);
        assert_eq!(
            indirizzi(&d, None).unwrap(),
            [format!("{CARTELLA}/x.jpg"), format!("{CARTELLA}/y.jpg")]
        );
    }

    /// Con la pagina vera salvata da Andrea (cartella `prove/`, non su GitHub): se non c'è, non si prova.
    #[test]
    fn pagina_salvata() {
        let cartella = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../prove");
        let Some(file) = std::fs::read_dir(cartella)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .map(|v| v.path())
            .find(|p| p.extension().is_some_and(|e| e == "html"))
        else {
            return;
        };
        let html = std::fs::read_to_string(file).unwrap();
        let d = Html::parse_document(&html);
        let elenco = indirizzi(&d, Some("un-aiuto-dalla-mamma-1")).unwrap();
        assert_eq!(elenco.len(), 28);
        assert!(elenco[0].ends_with("/un-aiuto-dalla-mamma-1-01.jpg"));
        assert!(elenco[27].ends_with("/un-aiuto-dalla-mamma-1-28.jpg"));
        assert_eq!(titolo(&d).unwrap(), "Un aiuto dalla mamma 1");
    }
}
