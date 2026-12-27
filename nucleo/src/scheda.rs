//! La scheda di un video: una pagina HTML semplicissima accanto al file, con la copertina,
//! i dati e la trama presi dalla pagina del sito. Si apre anche senza rete.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::sito::Sito;
use crate::web::Web;

#[derive(Default, Debug)]
pub struct Scheda {
    pub titolo: String,
    pub trama: String,
    /// Coppie come «Studio» e «Rocket», nell'ordine della pagina.
    pub dati: Vec<(String, String)>,
    pub categorie: Vec<String>,
    /// L'indirizzo della copertina.
    pub copertina: Option<String>,
}

/// Scrive `<nome del video>.html` (e la copertina) accanto a `video`.
/// `None` se il sito non ha schede.
pub fn salva(web: &Web, sito: &dyn Sito, url: &str, video: &Path) -> Result<Option<PathBuf>> {
    let Some(scheda) = sito.scheda(web, url)? else {
        return Ok(None);
    };
    let nome = video
        .file_stem()
        .and_then(|n| n.to_str())
        .context("nome del video")?;
    let file = video
        .file_name()
        .and_then(|n| n.to_str())
        .context("nome del video")?;
    // Senza copertina la scheda si fa lo stesso.
    let copertina = scheda.copertina.as_deref().and_then(|indirizzo| {
        let nome = format!("{nome}.jpg");
        let byte = web.byte(indirizzo, url).ok()?;
        std::fs::write(video.with_file_name(&nome), byte).ok()?;
        Some(nome)
    });
    let dove = video.with_extension("html");
    std::fs::write(&dove, pagina(&scheda, file, copertina.as_deref(), url))
        .with_context(|| format!("creazione di {}", dove.display()))?;
    Ok(Some(dove))
}

fn testo(t: &str) -> String {
    t.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Un file accanto alla pagina, come indirizzo.
fn accanto(file: &str) -> String {
    testo(
        &file
            .replace('%', "%25")
            .replace('#', "%23")
            .replace('?', "%3F"),
    )
}

fn pagina(s: &Scheda, video: &str, copertina: Option<&str>, origine: &str) -> String {
    let titolo = testo(&s.titolo);
    let video = accanto(video);
    let copertina = copertina.map_or(String::new(), |c| {
        format!("<img src=\"{}\" alt=\"Copertina\">\n", accanto(c))
    });
    let mut dati = String::new();
    for (voce, valore) in &s.dati {
        dati += &format!("<tr><th>{}</th><td>{}</td></tr>\n", testo(voce), testo(valore));
    }
    if !s.categorie.is_empty() {
        dati += &format!(
            "<tr><th>Categorie</th><td>{}</td></tr>\n",
            testo(&s.categorie.join(", "))
        );
    }
    format!(
        "<!doctype html>\n<html lang=\"it\">\n<meta charset=\"utf-8\">\n\
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
<title>{titolo}</title>\n\
<style>body{{font-family:system-ui,sans-serif;max-width:720px;margin:2em auto;padding:0 1em;line-height:1.5}}\
img,video{{width:100%}}th{{text-align:left;padding-right:1em;vertical-align:top}}</style>\n\
<h1>{titolo}</h1>\n{copertina}<table>\n{dati}</table>\n<p>{trama}</p>\n\
<video controls preload=\"none\" src=\"{video}\"></video>\n\
<p><a href=\"{video}\">Apri il video</a> · <a href=\"{origine}\">Pagina originale</a></p>\n",
        trama = testo(&s.trama),
        origine = testo(origine),
    )
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn la_pagina_non_si_fa_iniettare() {
        let s = Scheda {
            titolo: "A <b> & \"c\"".into(),
            ..Default::default()
        };
        let p = pagina(&s, "film #1.mp4", None, "https://a/");
        assert!(p.contains("A &lt;b&gt; &amp; &quot;c&quot;"));
        assert!(p.contains("src=\"film %231.mp4\""));
        assert!(!p.contains("<img"));
    }
}
