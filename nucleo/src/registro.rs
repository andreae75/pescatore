//! Il log di uno scarico: un file di testo per ogni scarico, scritto riga per riga
//! (resta anche se il programma si chiude a metà). Senza questo, gli errori dei siti
//! sono impossibili da capire dopo.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

use time::OffsetDateTime;
use time::macros::format_description;

pub struct Registro {
    file: Option<File>,
    percorso: Option<PathBuf>,
    inizio: Instant,
}

impl Registro {
    /// Crea il file del log in `cartella` (la cartella dello scarico).
    /// Se non ci riesce lo scarico va avanti lo stesso.
    pub fn nuovo(cartella: &Path, sito: &str, url: &str) -> Self {
        let inizio = Instant::now();
        let adesso = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
        let mut r = Registro {
            file: None,
            percorso: None,
            inizio,
        };
        let momento = adesso
            .format(format_description!(
                "[year]-[month]-[day]_[hour][minute][second]"
            ))
            .unwrap_or_else(|_| "senza-data".into());
        // Uno scarico rilanciato fa un altro log, senza pestare i vecchi.
        for n in 0..100 {
            let nome = if n == 0 {
                format!("log_{momento}.log")
            } else {
                format!("log_{momento}_{n}.log")
            };
            let percorso = cartella.join(nome);
            if let Ok(file) = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&percorso)
            {
                r.file = Some(file);
                r.percorso = Some(percorso);
                break;
            }
        }
        let _ = (sito, url);
        r.riga_semplice(&format!(
            "Pescatore {} - log dello scarico",
            env!("CARGO_PKG_VERSION")
        ));
        r.riga_semplice(&format!(
            "Inizio: {}",
            adesso
                .format(format_description!(
                    "[year]-[month]-[day] [hour]:[minute]:[second] [offset_hour sign:mandatory]:[offset_minute]"
                ))
                .unwrap_or_default()
        ));
        r
    }

    pub fn percorso(&self) -> Option<&Path> {
        self.percorso.as_deref()
    }

    fn riga_semplice(&mut self, testo: &str) {
        if let Some(f) = &mut self.file {
            let _ = writeln!(f, "{testo}");
            let _ = f.flush();
        }
    }

    /// Una riga col tempo trascorso dall'inizio: `[+12.34s] testo`.
    pub fn riga(&mut self, testo: impl AsRef<str>) {
        let t = self.inizio.elapsed().as_secs_f64();
        self.riga_semplice(&format!("[+{t:.2}s] {}", testo.as_ref()));
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn scrive_righe_e_non_si_pesta() {
        let d = std::env::temp_dir().join(format!("pescatore-registro-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let mut a = Registro::nuovo(&d, "sito", "https://x.org/g/uno");
        let b = Registro::nuovo(&d, "sito", "https://x.org/g/uno");
        assert_ne!(a.percorso(), b.percorso());
        a.riga("prova");
        let testo = std::fs::read_to_string(a.percorso().unwrap()).unwrap();
        assert!(testo.starts_with("Pescatore "));
        assert!(testo.contains("Inizio: ") && testo.contains("] prova"));
        assert!(
            a.percorso()
                .unwrap()
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("log_")
        );
        // Con una cartella che non esiste non scrive e non si lamenta.
        let mut n = Registro::nuovo(&d.join("manca"), "sito", "https://x.org/g/uno");
        n.riga("niente");
        assert!(n.percorso().is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}
