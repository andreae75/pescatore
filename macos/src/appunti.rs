//! Gli appunti: quando si copia l'indirizzo di un sito supportato, finisce nella barra.
//! Il testo copiato si guarda solo qui, non si salva e non va nei log.

use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use pescatore_nucleo::sito::trova;

pub struct Appunti {
    /// macOS aumenta questo numero a ogni copia: finché è uguale non si legge nulla.
    visto: isize,
}

impl Appunti {
    /// Quello che è già negli appunti all'avvio non conta.
    pub fn nuovi() -> Self {
        Appunti {
            visto: NSPasteboard::generalPasteboard().changeCount(),
        }
    }

    /// Gli indirizzi appena copiati, se ce ne sono di supportati.
    pub fn novita(&mut self) -> Option<String> {
        let tavola = NSPasteboard::generalPasteboard();
        let ora = tavola.changeCount();
        if ora == self.visto {
            return None;
        }
        self.visto = ora;
        let testo = tavola.stringForType(unsafe { NSPasteboardTypeString })?.to_string();
        indirizzi_supportati(&testo)
    }
}

fn indirizzi_supportati(testo: &str) -> Option<String> {
    let indirizzi: Vec<&str> = testo
        .split_whitespace()
        .filter(|p| p.starts_with("https://") || p.starts_with("http://"))
        .filter(|p| trova(p).is_some())
        .collect();
    (!indirizzi.is_empty()).then(|| indirizzi.join(" "))
}
