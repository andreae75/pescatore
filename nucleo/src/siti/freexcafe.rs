//! freexcafe: le pagine d'indice mostrano le miniature; il file grande si ricava
//! dall'indirizzo della miniatura. Le pagine successive (index2.php, index3.php…) si cercano a tentativi.

use std::collections::HashSet;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use regex::Regex;
use scraper::{Html, Selector};
use url::Url;

use crate::sito::{Formato, Galleria, Immagine, Origine, Sito};
use crate::web::Web;

const PAUSA: Duration = Duration::from_secs(1);

pub struct FreexCafe;

fn selettore(testo: &str) -> Result<Selector> {
    Selector::parse(testo).map_err(|e| anyhow!("{e}"))
}

fn titolo(documento: &Html, url: &str) -> Result<String> {
    if let Some(t) = documento.select(&selettore("title")?).next() {
        let grezzo = t.text().collect::<String>();
        // Toglie il nome del sito in coda ("… - freexcafe", "… | qualcosa.com").
        let r = Regex::new(r"(?i)\s*[|\-–—]\s*(?:free\s*x?\s*cafe|\S+\.(?:com|net|org)).*$")?;
        let t = r.replace(grezzo.trim(), "").trim().to_string();
        if !t.is_empty() {
            return Ok(t);
        }
    }
    // Ripiego: il penultimo pezzo del percorso, cioè il nome della galleria.
    let pezzi: Vec<String> = Url::parse(url)
        .map(|u| {
            u.path()
                .split('/')
                .filter(|p| !p.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    Ok(pezzi
        .len()
        .checked_sub(2)
        .map_or("gallery".into(), |i| pezzi[i].clone()))
}

/// Gli indirizzi dei file grandi in una pagina d'indice. Due schemi noti:
/// - miniature con codice: `/pics/pageNNN.php` con `/img/<codice>-thumbLxA.jpg` → `/pics/<codice>.jpg`
/// - miniature numerate: `/pics/photoN.php` con `/img/N.jpg` → `/pics/picsN.jpg`
fn file_grandi(documento: &Html, pagina: &str) -> Result<Vec<String>> {
    let base = Url::parse(pagina)?;
    let (r_pagina, r_foto) = (
        Regex::new(r"/pics/page\d+\.php$")?,
        Regex::new(r"/pics/photo(\d+)\.php$")?,
    );
    let (r_codice, r_numero) = (
        Regex::new(r"/img/([a-f0-9]+)-thumb\d+x\d+(\.\w+)$")?,
        Regex::new(r"/img/\d+\.\w+$")?,
    );
    let r_ext = Regex::new(r"(\.\w+)$")?;
    let img = selettore("img[src]")?;
    let mut visti = HashSet::new();
    let mut trovati = Vec::new();
    for a in documento.select(&selettore("a[href]")?) {
        let (Some(href), Some(i)) = (a.value().attr("href"), a.select(&img).next()) else {
            continue;
        };
        let (Ok(href), Some(src)) = (
            base.join(href),
            i.value().attr("src").and_then(|s| base.join(s).ok()),
        ) else {
            continue;
        };
        let (href, src) = (href.to_string(), src.to_string());
        let grande = if r_pagina.is_match(&href) {
            let c = r_codice.replace(&src, "/pics/$1$2").to_string();
            (c != src).then_some(c)
        } else if let Some(n) = r_foto.captures(&href) {
            let ext = r_ext
                .captures(&src)
                .map_or(".jpg".to_string(), |e| e[1].to_string());
            let c = r_numero
                .replace(&src, format!("/pics/pics{}{ext}", &n[1]))
                .to_string();
            (c != src).then_some(c)
        } else {
            None
        };
        if let Some(g) = grande {
            if visti.insert(g.clone()) {
                trovati.push(g);
            }
        }
    }
    Ok(trovati)
}

/// `index.php` → `index2.php` → `index3.php`…
fn indirizzo_successivo(corrente: &str) -> Option<String> {
    let mut url = Url::parse(corrente).ok()?;
    let r = Regex::new(r"index(\d*)\.php$").ok()?;
    let numero = r.captures(url.path())?[1].parse::<u32>().unwrap_or(1) + 1;
    let nuovo = r
        .replace(url.path(), format!("index{numero}.php"))
        .to_string();
    url.set_path(&nuovo);
    Some(url.to_string())
}

impl Sito for FreexCafe {
    fn nome(&self) -> &'static str {
        "freexcafe"
    }

    fn indirizzo(&self) -> &'static str {
        "https://www.freexcafe.com/"
    }

    fn cosa_scarica(&self) -> &'static str {
        "Una galleria"
    }

    fn esempio(&self) -> &'static str {
        "https://www.freexcafe.com/nome-galleria/index.php"
    }

    fn riconosce(&self, url: &str) -> bool {
        url.contains("freexcafe.com")
    }

    fn galleria(&self, web: &Web, url: &str, stato: &dyn Fn(&str)) -> Result<Galleria> {
        stato("Leggo la galleria…");
        let primo = Html::parse_document(&web.html(url, "")?);
        let titolo = titolo(&primo, url)?;

        let mut file = Vec::new();
        let mut visti = HashSet::new();
        let mut pagina = url.to_string();
        let mut documento = primo;
        loop {
            visti.insert(pagina.clone());
            for f in file_grandi(&documento, &pagina)? {
                if !file.contains(&f) {
                    file.push(f);
                }
            }
            stato(&format!("Cerco le immagini: {} finora", file.len()));
            let Some(avanti) = indirizzo_successivo(&pagina).filter(|a| !visti.contains(a)) else {
                break;
            };
            if !web.esiste(&avanti) {
                break;
            }
            std::thread::sleep(PAUSA);
            documento = Html::parse_document(&web.html(&avanti, "")?);
            pagina = avanti;
        }
        if file.is_empty() {
            bail!(
                "nessuna immagine trovata: il sito potrebbe richiedere un altro modo di leggerlo"
            );
        }
        let immagini = file
            .into_iter()
            .map(|f| Immagine {
                nome: None,
                origine: Origine::Url(f),
                referer: url.to_string(),
            })
            .collect();
        Ok(Galleria { titolo, immagini })
    }

    fn formato(&self) -> Formato {
        Formato::Cartella
    }

    fn solo_immagini(&self) -> bool {
        true
    }

    fn pausa(&self) -> Duration {
        PAUSA
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn miniature_con_codice() {
        let d = Html::parse_document(
            r#"<a href="/pics/page123.php"><img src="/img/abc123-thumb160x220.jpg"></a>
               <a href="/pics/page123.php"><img src="/img/abc123-thumb160x220.jpg"></a>
               <a href="/altro.php"><img src="/img/zzz-thumb1x1.jpg"></a>"#,
        );
        assert_eq!(
            file_grandi(&d, "https://www.freexcafe.com/g/index.php").unwrap(),
            ["https://www.freexcafe.com/pics/abc123.jpg"]
        );
    }

    #[test]
    fn miniature_numerate() {
        let d = Html::parse_document(r#"<a href="photo7.php"><img src="../img/7.png"></a>"#);
        assert_eq!(
            file_grandi(&d, "https://www.freexcafe.com/pics/index.php").unwrap(),
            ["https://www.freexcafe.com/pics/pics7.png"]
        );
    }

    #[test]
    fn pagine_successive() {
        assert_eq!(
            indirizzo_successivo("https://x.com/g/index.php").as_deref(),
            Some("https://x.com/g/index2.php")
        );
        assert_eq!(
            indirizzo_successivo("https://x.com/g/index9.php").as_deref(),
            Some("https://x.com/g/index10.php")
        );
        assert_eq!(indirizzo_successivo("https://x.com/g/"), None);
    }

    #[test]
    fn titolo_senza_il_nome_del_sito() {
        let d = Html::parse_document("<title>Una modella - FreexCafe</title>");
        assert_eq!(
            titolo(&d, "https://x.com/a/b/index.php").unwrap(),
            "Una modella"
        );
        let d = Html::parse_document("<p>niente</p>");
        assert_eq!(titolo(&d, "https://x.com/nome/index.php").unwrap(), "nome");
    }
}
