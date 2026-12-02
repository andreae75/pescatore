//! Le preferenze, in `impostazioni.ini` nella cartella di configurazione
//! (`~/.config/pescatore/` su Linux, `%APPDATA%\pescatore\` su Windows).
//! I cookie dei siti stanno qui, nel file tuo: mai nel codice e mai su GitHub.

use std::path::PathBuf;

use crate::sito::Formato;

const GRUPPO: &str = "[Pescatore]";

#[derive(Clone)]
pub struct Impostazioni {
    /// Dove si salvano le gallerie.
    pub cartella: PathBuf,
    /// `None` = quello di ogni sito (4chan e freexcafe cartella, gli altri CBR).
    pub formato: Option<Formato>,
    /// Per e-hentai, come `ipb_member_id=…; ipb_pass_hash=…; sk=…`.
    pub cookie_ehentai: Option<String>,
    /// Solo Windows: su GNOME ci pensa il gestore delle finestre.
    pub in_primo_piano: bool,
}

impl Default for Impostazioni {
    fn default() -> Self {
        Impostazioni {
            cartella: dirs::picture_dir()
                .or_else(dirs::home_dir)
                .unwrap_or_default()
                .join("Pescatore"),
            formato: None,
            cookie_ehentai: None,
            in_primo_piano: false,
        }
    }
}

impl Impostazioni {
    fn percorso() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_default()
            .join("pescatore")
            .join("impostazioni.ini")
    }

    pub fn carica() -> Self {
        Self::da_testo(&std::fs::read_to_string(Self::percorso()).unwrap_or_default())
    }

    pub fn salva(&self) {
        let percorso = Self::percorso();
        if let Some(cartella) = percorso.parent() {
            let _ = std::fs::create_dir_all(cartella);
        }
        if let Err(e) = std::fs::write(&percorso, self.testo()) {
            eprintln!("Impossibile salvare le impostazioni: {e}");
        }
    }

    /// Il cookie per un sito, dal nome della voce (`Sito::cookie`).
    pub fn cookie(&self, voce: &str) -> Option<String> {
        match voce {
            "cookie_ehentai" => self.cookie_ehentai.clone(),
            _ => None,
        }
    }

    fn da_testo(testo: &str) -> Self {
        let mut imp = Self::default();
        let mut dentro = false;
        for riga in testo.lines().map(str::trim) {
            if riga.starts_with('[') {
                dentro = riga == GRUPPO;
                continue;
            }
            let Some((chiave, valore)) = riga.split_once('=').filter(|_| dentro) else {
                continue;
            };
            let valore = valore.trim();
            match chiave.trim() {
                "cartella" if !valore.is_empty() => imp.cartella = valore.into(),
                "formato" => {
                    imp.formato = match valore {
                        "cartella" => Some(Formato::Cartella),
                        "cbr" => Some(Formato::Cbr),
                        _ => None,
                    }
                }
                "in_primo_piano" => imp.in_primo_piano = valore.parse().unwrap_or(false),
                "cookie_ehentai" => {
                    imp.cookie_ehentai = Some(valore.to_string()).filter(|v| !v.is_empty())
                }
                _ => {}
            }
        }
        imp
    }

    fn testo(&self) -> String {
        let formato = match self.formato {
            None => "auto",
            Some(Formato::Cartella) => "cartella",
            Some(Formato::Cbr) => "cbr",
        };
        format!(
            "{GRUPPO}\ncartella={}\nformato={formato}\nin_primo_piano={}\ncookie_ehentai={}\n",
            self.cartella.display(),
            self.in_primo_piano,
            self.cookie_ehentai.as_deref().unwrap_or("")
        )
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn scrive_e_rilegge() {
        let imp = Impostazioni::da_testo(
            "[Pescatore]\ncartella=D:\\Foto\nformato=cbr\nin_primo_piano=true\ncookie_ehentai=sk=1; ipb_member_id=2\n",
        );
        assert_eq!(imp.cartella, PathBuf::from("D:\\Foto"));
        assert_eq!(imp.formato, Some(Formato::Cbr));
        assert!(imp.in_primo_piano);
        assert_eq!(
            imp.cookie("cookie_ehentai").as_deref(),
            Some("sk=1; ipb_member_id=2")
        );
        assert!(imp.cookie("altro").is_none());
        assert_eq!(Impostazioni::da_testo(&imp.testo()).testo(), imp.testo());
    }

    #[test]
    fn senza_file_valgono_i_predefiniti() {
        let imp = Impostazioni::da_testo("");
        assert!(imp.formato.is_none() && imp.cookie_ehentai.is_none() && !imp.in_primo_piano);
        assert!(imp.cartella.ends_with("Pescatore"));
    }
}
