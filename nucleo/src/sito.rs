//! Cosa deve saper fare un sito, e come se ne trova uno dall'indirizzo.

use std::time::Duration;

use anyhow::{Result, bail};

use crate::siti::{ehentai, freexcafe, hentaifox, hentaiita, quattrochan};
use crate::web::Web;

/// Dove si trova l'immagine.
pub enum Origine {
    /// Indirizzo diretto del file.
    Url(String),
    /// Pagina da cui ricavare il file (e-hentai: una pagina per immagine).
    Pagina(String),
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
    fn riconosce(&self, url: &str) -> bool;

    /// Titolo e elenco delle immagini. `stato` riceve i messaggi di avanzamento.
    fn galleria(&self, web: &Web, url: &str, stato: &dyn Fn(&str)) -> Result<Galleria>;

    /// Per le immagini con `Origine::Pagina`: l'indirizzo del file.
    fn risolvi(&self, _web: &Web, pagina: &str) -> Result<String> {
        bail!("{} non usa pagine intermedie ({pagina})", self.nome())
    }

    fn formato(&self) -> Formato {
        Formato::Cbr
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

static SITI: [&dyn Sito; 5] = [
    &quattrochan::QuattroChan,
    &ehentai::EHentai,
    &hentaifox::HentaiFox,
    &freexcafe::FreexCafe,
    &hentaiita::HentaiIta,
];

pub fn siti() -> &'static [&'static dyn Sito] {
    &SITI
}

/// Il sito che sa leggere questo indirizzo.
pub fn trova(url: &str) -> Option<&'static dyn Sito> {
    SITI.iter().copied().find(|s| s.riconosce(url))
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
    fn pulisce_i_nomi() {
        assert_eq!(pulisci("a/b\\c:d"), "a_b_c_d");
        assert_eq!(pulisci(".."), "senza_nome");
        assert_eq!(pulisci("  ciao  "), "ciao");
        assert!(!pulisci("../../etc/passwd").contains('/'));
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
        assert!(trova("https://example.com/").is_none());
    }
}
