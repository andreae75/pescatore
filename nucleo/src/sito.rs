//! Cosa deve saper fare un sito, e come se ne trova uno dall'indirizzo.

use std::time::Duration;

use anyhow::{Result, bail};

use crate::siti::{
    ehentai, freexcafe, hentaiarchive, hentaifox, hentaiita, japanworldporn, njavtv, quattrochan,
};
use crate::scheda::Scheda;
use crate::web::Web;

/// Dove si trova l'immagine.
pub enum Origine {
    /// Indirizzo diretto del file.
    Url(String),
    /// Pagina da cui ricavare il file (e-hentai: una pagina per immagine).
    Pagina(String),
    /// Un pezzo di video cifrato AES-128.
    Cifrato {
        url: String,
        chiave: [u8; 16],
        iv: [u8; 16],
    },
}

pub struct Immagine {
    /// Nome del file salvato. Senza, si usa "numero_nomeoriginale".
    pub nome: Option<String>,
    pub origine: Origine,
    pub referer: String,
}

pub struct Galleria {
    pub titolo: String,
    pub immagini: Vec<Immagine>,
}

/// Come si lascia il risultato.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Formato {
    Cartella,
    /// Un file .cbr (in realtà uno zip, come negli script originali), poi la cartella si toglie.
    Cbr,
}

pub trait Sito: Sync {
    fn nome(&self) -> &'static str;
    /// La pagina principale del sito: il collegamento nell'elenco dei siti supportati.
    fn indirizzo(&self) -> &'static str;
    /// Cosa si scarica, in poche parole ("Un capitolo").
    fn cosa_scarica(&self) -> &'static str;
    /// Un indirizzo di esempio, di quelli che si incollano (lo riconosce `riconosce`).
    fn esempio(&self) -> &'static str;
    fn riconosce(&self, url: &str) -> bool;

    /// Titolo e elenco delle immagini. `stato` riceve i messaggi di avanzamento.
    fn galleria(&self, web: &Web, url: &str, stato: &dyn Fn(&str)) -> Result<Galleria>;

    /// Per le immagini con `Origine::Pagina`: l'indirizzo del file.
    fn risolvi(&self, _web: &Web, pagina: &str) -> Result<String> {
        bail!("{} non usa pagine intermedie ({pagina})", self.nome())
    }

    /// Il nome della cartella dello scarico, ricavato dal solo indirizzo (così è stabile
    /// e si conosce prima di leggere la pagina). Di solito l'ultimo pezzo del percorso.
    fn nome_cartella(&self, url: &str) -> String {
        ultimo_pezzo(url).unwrap_or_else(|| "senza-nome".into())
    }

    fn formato(&self) -> Formato {
        Formato::Cbr
    }
    /// Le «immagini» sono i pezzi di un video: alla fine si uniscono in un file solo,
    /// qualunque formato sia scelto nelle impostazioni.
    fn video(&self) -> bool {
        false
    }
    /// I dati della pagina, per la scheda HTML accanto al video.
    fn scheda(&self, _web: &Web, _url: &str) -> Result<Option<Scheda>> {
        Ok(None)
    }
    /// I siti che a volte rispondono con una pagina d'errore al posto dell'immagine.
    fn solo_immagini(&self) -> bool {
        false
    }
    /// Pausa fra un'immagine e l'altra, per non pesare sul sito.
    fn pausa(&self) -> Duration {
        Duration::from_secs(1)
    }
    fn tentativi(&self) -> u32 {
        5
    }
    /// Attesa prima del tentativo successivo (`tentativo` parte da 1).
    fn attesa(&self, tentativo: u32) -> Duration {
        Duration::from_secs(10 * u64::from(tentativo))
    }
    /// Il nome della voce nella configurazione per i cookie, se il sito li usa.
    fn cookie(&self) -> Option<&'static str> {
        None
    }
}

static SITI: [&dyn Sito; 8] = [
    &quattrochan::QuattroChan,
    &ehentai::EHentai,
    &hentaifox::HentaiFox,
    &freexcafe::FreexCafe,
    &hentaiita::HentaiIta,
    &hentaiarchive::HentaiArchive,
    &njavtv::NJAVTV,
    &japanworldporn::JapanWorldPorn,
];

pub fn siti() -> &'static [&'static dyn Sito] {
    &SITI
}

/// Il sito che sa leggere questo indirizzo.
pub fn trova(url: &str) -> Option<&'static dyn Sito> {
    SITI.iter().copied().find(|s| s.riconosce(url))
}

/// L'icona del sito (ICO o PNG, com'è): `/favicon.ico`, o quella che indica la pagina principale.
pub fn icona(sito: &dyn Sito) -> Option<Vec<u8>> {
    let web = Web::nuovo(None);
    let base = url::Url::parse(sito.indirizzo()).ok()?;
    let solita = base.join("/favicon.ico").ok()?;
    web.byte(solita.as_str(), "").ok().or_else(|| {
        let pagina = web.html(base.as_str(), "").ok()?;
        let indicata = icona_indicata(&pagina)?;
        web.byte(base.join(&indicata).ok()?.as_str(), "").ok()
    })
}

fn icona_indicata(pagina: &str) -> Option<String> {
    let documento = scraper::Html::parse_document(pagina);
    let link = scraper::Selector::parse(r#"link[rel~="icon"]"#).ok()?;
    documento
        .select(&link)
        .find_map(|l| l.value().attr("href"))
        .map(str::to_string)
}

/// L'ultimo pezzo non vuoto del percorso di un indirizzo, senza `index.php` e simili.
pub fn ultimo_pezzo(url: &str) -> Option<String> {
    let senza = url.split(['?', '#']).next()?;
    let resto = senza.split_once("://").map_or(senza, |(_, r)| r);
    let percorso = resto.split_once('/')?.1;
    percorso
        .split('/')
        .rev()
        .find(|p| !p.is_empty() && !p.to_lowercase().starts_with("index"))
        .map(str::to_string)
}

/// Toglie dai nomi i caratteri che Windows non accetta e i separatori di percorso.
pub fn pulisci(nome: &str) -> String {
    let pulito: String = nome
        .chars()
        .map(|c| {
            if "\\/*?:\"<>|".contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let pulito = pulito.trim().trim_matches('.').trim();
    if pulito.is_empty() {
        "senza_nome".into()
    } else {
        pulito.chars().take(150).collect()
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn trova_l_icona_nella_pagina() {
        let pagina = r#"<head><link rel="shortcut icon" href="/img/i.png"></head>"#;
        assert_eq!(icona_indicata(pagina).as_deref(), Some("/img/i.png"));
    }

    #[test]
    fn pulisce_i_nomi() {
        assert_eq!(pulisci("a/b\\c:d"), "a_b_c_d");
        assert_eq!(pulisci(".."), "senza_nome");
        assert_eq!(pulisci("  ciao  "), "ciao");
        assert!(!pulisci("../../etc/passwd").contains('/'));
    }

    #[test]
    fn ultimo_pezzo_dell_indirizzo() {
        assert_eq!(
            ultimo_pezzo("https://hentai-ita.io/un-aiuto-dalla-mamma-1/?x=1").as_deref(),
            Some("un-aiuto-dalla-mamma-1")
        );
        assert_eq!(
            ultimo_pezzo("https://www.freexcafe.com/modella-uno/index2.php").as_deref(),
            Some("modella-uno")
        );
        assert_eq!(ultimo_pezzo("https://example.com/"), None);
    }

    #[test]
    fn ogni_sito_ha_le_sue_informazioni() {
        assert_eq!(siti().len(), 8);
        for s in siti() {
            assert!(s.indirizzo().starts_with("https://"), "{}", s.nome());
            assert!(!s.cosa_scarica().is_empty(), "{}", s.nome());
            // L'esempio è davvero di quel sito e dà una cartella.
            assert_eq!(trova(s.esempio()).map(|t| t.nome()), Some(s.nome()));
            assert!(!s.nome_cartella(s.esempio()).is_empty());
            assert!(!s.nome_cartella(s.esempio()).contains('/'));
        }
    }

    #[test]
    fn riconosce_il_sito() {
        assert_eq!(
            trova("https://boards.4chan.org/wg/thread/123").map(|s| s.nome()),
            Some("4chan")
        );
        assert_eq!(
            trova("https://e-hentai.org/g/1/abc/").map(|s| s.nome()),
            Some("e-hentai")
        );
        assert_eq!(
            trova("https://hentaifox.com/gallery/101378/").map(|s| s.nome()),
            Some("hentaifox")
        );
        assert_eq!(
            trova("https://hentai-ita.io/un-aiuto-dalla-mamma-1/").map(|s| s.nome()),
            Some("hentai-ita")
        );
        assert_eq!(
            trova("https://njavtv.com/dm85/en/miae-312").map(|s| s.nome()),
            Some("nJAVTV")
        );
        assert!(trova("https://example.com/").is_none());
    }
}
