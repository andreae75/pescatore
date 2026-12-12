//! hentai-archive.com: un fumetto è una pagina con tutte le pagine dentro, ognuna un
//! collegamento `a.comic__page` al file su `images.hentai-archive.com`. Il server delle
//! immagini risponde 403 senza la pagina come referer.

use std::collections::HashSet;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use scraper::{Html, Selector};

use crate::sito::{Galleria, Immagine, Origine, Sito};
use crate::web::Web;

pub struct HentaiArchive;

fn selettore(testo: &str) -> Result<Selector> {
    Selector::parse(testo).map_err(|e| anyhow!("{e}"))
}

/// Il nome del fumetto nell'indirizzo: `…/tentazione-fraterna/` → `tentazione-fraterna`.
fn nome_nell_indirizzo(url: &str) -> Option<String> {
    let senza = url.split(['?', '#']).next()?;
    let resto = senza.split_once("hentai-archive.com/")?.1;
    resto.split('/').find(|p| !p.is_empty()).map(str::to_string)
}

fn titolo(documento: &Html) -> Result<String> {
    let t = documento
        .select(&selettore("h1")?)
        .next()
        .map(|h| h.text().collect::<String>().trim().to_string())
        .unwrap_or_default();
    Ok(if t.is_empty() { "hentai-archive".into() } else { t })
}

/// Le pagine del fumetto, nell'ordine della pagina, senza doppioni.
fn indirizzi(documento: &Html) -> Result<Vec<String>> {
    let mut visti = HashSet::new();
    Ok(documento
        .select(&selettore("a.comic__page")?)
        .filter_map(|a| a.value().attr("href"))
        .filter(|u| u.starts_with("http"))
        .map(str::to_string)
        .filter(|u| visti.insert(u.clone()))
        .collect())
}

impl Sito for HentaiArchive {
    fn nome(&self) -> &'static str {
        "hentai-archive"
    }

    fn indirizzo(&self) -> &'static str {
        "https://www.hentai-archive.com/"
    }

    fn cosa_scarica(&self) -> &'static str {
        "Un fumetto"
    }

    fn esempio(&self) -> &'static str {
        "https://www.hentai-archive.com/nome-del-fumetto/"
    }

    fn riconosce(&self, url: &str) -> bool {
        nome_nell_indirizzo(url).is_some()
    }

    fn galleria(&self, web: &Web, url: &str, stato: &dyn Fn(&str)) -> Result<Galleria> {
        stato("Leggo la pagina…");
        let documento = Html::parse_document(&web.html(url, "")?);
        let elenco = indirizzi(&documento).context("lettura delle immagini")?;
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

    /// Il nome del fumetto nell'indirizzo: `tentazione-fraterna`.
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

    const IMMAGINI: &str = "https://images.hentai-archive.com/1/Un_Fumetto";

    #[test]
    fn nome_dall_indirizzo() {
        assert_eq!(
            nome_nell_indirizzo("https://www.hentai-archive.com/tentazione-fraterna/").as_deref(),
            Some("tentazione-fraterna")
        );
        assert!(nome_nell_indirizzo("https://www.hentai-archive.com/").is_none());
        assert!(nome_nell_indirizzo("https://hentai-ita.io/x/").is_none());
    }

    #[test]
    fn pagine_in_ordine_senza_il_resto() {
        let html = format!(
            r#"<title>Un fumetto - Hentai Archive</title><h1 class="title-post">Un fumetto</h1>
            <a href="{IMMAGINI}/Un_Fumetto_1.webp" class="comic__page" data-comic-page><img src="{IMMAGINI}/Un_Fumetto_1.webp"></a>
            <a href="{IMMAGINI}/Un_Fumetto_2.webp" class="comic__page" data-comic-page><img src="{IMMAGINI}/Un_Fumetto_2.webp"></a>
            <a href="{IMMAGINI}/Un_Fumetto_10.webp" class="comic__page" data-comic-page></a>
            <a href="{IMMAGINI}/Un_Fumetto_2.webp" class="comic__page"></a>
            <a href="https://www.hentai-archive.com/wp-content/uploads/logo.png">logo</a>"#
        );
        let d = Html::parse_document(&html);
        assert_eq!(titolo(&d).unwrap(), "Un fumetto");
        assert_eq!(
            indirizzi(&d).unwrap(),
            [
                format!("{IMMAGINI}/Un_Fumetto_1.webp"),
                format!("{IMMAGINI}/Un_Fumetto_2.webp"),
                format!("{IMMAGINI}/Un_Fumetto_10.webp"),
            ]
        );
    }
}
