//! 4chan: un thread, con l'API JSON pubblica del sito.

use std::collections::HashSet;
use std::time::Duration;

use anyhow::{Result, bail};
use regex::Regex;
use serde_json::Value;

use crate::sito::{Formato, Galleria, Immagine, Origine, Sito};
use crate::web::Web;

const ESTENSIONI: [&str; 4] = [".jpg", ".jpeg", ".png", ".gif"];

pub struct QuattroChan;

/// (bacheca, numero del thread)
fn parti(url: &str) -> Option<(String, String)> {
    let r = Regex::new(r"boards\.4chan(?:nel)?\.org/([^/]+)/thread/(\d+)").ok()?;
    let c = r.captures(url)?;
    Some((c[1].to_string(), c[2].to_string()))
}

/// Le immagini di un thread, col nome che aveva chi le ha caricate.
fn immagini(bacheca: &str, dati: &Value) -> Vec<Immagine> {
    let mut usati = HashSet::new();
    let mut elenco = Vec::new();
    let Some(post) = dati.get("posts").and_then(Value::as_array) else {
        return elenco;
    };
    for p in post {
        let (Some(tim), Some(ext)) = (
            p.get("tim").and_then(Value::as_u64),
            p.get("ext").and_then(Value::as_str),
        ) else {
            continue;
        };
        let ext = ext.to_lowercase();
        if !ESTENSIONI.contains(&ext.as_str()) {
            continue;
        }
        let nome = p.get("filename").and_then(Value::as_str).unwrap_or("");
        let mut locale = format!("{nome}{ext}");
        // Due file con lo stesso nome nello stesso thread: il secondo non deve sparire.
        if nome.is_empty() || !usati.insert(locale.clone()) {
            locale = format!("{nome}_{tim}{ext}");
            usati.insert(locale.clone());
        }
        elenco.push(Immagine {
            nome: Some(locale),
            origine: Origine::Url(format!("https://i.4cdn.org/{bacheca}/{tim}{ext}")),
            referer: String::new(),
        });
    }
    elenco
}

impl Sito for QuattroChan {
    fn nome(&self) -> &'static str {
        "4chan"
    }

    fn indirizzo(&self) -> &'static str {
        "https://boards.4chan.org/"
    }

    fn cosa_scarica(&self) -> &'static str {
        "Le immagini di un thread"
    }

    fn esempio(&self) -> &'static str {
        "https://boards.4chan.org/g/thread/12345678"
    }

    fn riconosce(&self, url: &str) -> bool {
        parti(url).is_some()
    }

    fn galleria(&self, web: &Web, url: &str, _stato: &dyn Fn(&str)) -> Result<Galleria> {
        let Some((bacheca, thread)) = parti(url) else {
            bail!("indirizzo di 4chan non valido: {url}");
        };
        let dati = web.json(&format!(
            "https://a.4cdn.org/{bacheca}/thread/{thread}.json"
        ))?;
        Ok(Galleria {
            titolo: format!("4chan_{bacheca}_{thread}"),
            immagini: immagini(&bacheca, &dati),
        })
    }

    fn nome_cartella(&self, url: &str) -> String {
        parti(url).map_or("senza-nome".into(), |(b, t)| format!("{b}_{t}"))
    }

    fn formato(&self) -> Formato {
        Formato::Cartella
    }

    fn pausa(&self) -> Duration {
        Duration::ZERO
    }

    fn tentativi(&self) -> u32 {
        3
    }

    fn attesa(&self, tentativo: u32) -> Duration {
        Duration::from_secs(5 * u64::from(tentativo))
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn legge_l_indirizzo() {
        assert_eq!(
            parti("https://boards.4chan.org/wg/thread/12345678#p1"),
            Some(("wg".into(), "12345678".into()))
        );
        assert_eq!(
            parti("https://boards.4channel.org/g/thread/9/slug"),
            Some(("g".into(), "9".into()))
        );
        assert!(parti("https://boards.4chan.org/wg/").is_none());
    }

    #[test]
    fn cartella_dal_thread() {
        assert_eq!(
            QuattroChan.nome_cartella("https://boards.4chan.org/wg/thread/12345678/slug"),
            "wg_12345678"
        );
    }

    #[test]
    fn immagini_del_thread() {
        let dati: Value = serde_json::json!({"posts": [
            {"no": 1, "tim": 1111, "ext": ".JPG", "filename": "uno"},
            {"no": 2},
            {"no": 3, "tim": 2222, "ext": ".webm", "filename": "video"},
            {"no": 4, "tim": 3333, "ext": ".jpg", "filename": "uno"},
            {"no": 5, "tim": 4444, "ext": ".png", "filename": "../due"}
        ]});
        let i = immagini("wg", &dati);
        let nomi: Vec<_> = i.iter().map(|x| x.nome.clone().unwrap()).collect();
        assert_eq!(nomi, ["uno.jpg", "uno_3333.jpg", "../due.png"]);
        let Origine::Url(u) = &i[0].origine else {
            panic!()
        };
        assert_eq!(u, "https://i.4cdn.org/wg/1111.jpg");
    }
}
