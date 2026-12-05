//! Gli appunti: quando si copia l'indirizzo di un sito supportato, finisce nella barra.
//! Il testo copiato si guarda solo qui, non si salva e non va nei log.

use pescatore_nucleo::sito::trova;
use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;

pub struct Appunti {
    /// Windows aumenta questo numero a ogni copia: finché è uguale non si legge nulla.
    visto: u32,
}

impl Appunti {
    /// Quello che è già negli appunti all'avvio non conta.
    pub fn nuovi() -> Self {
        Appunti { visto: numero() }
    }

    /// Gli indirizzi appena copiati, se ce ne sono di supportati.
    pub fn novita(&mut self) -> Option<String> {
        let ora = numero();
        if ora == self.visto {
            return None;
        }
        // Se un altro programma tiene ancora gli appunti si riprova al giro dopo.
        let testo = match arboard::Clipboard::new().and_then(|mut a| a.get_text()) {
            Ok(testo) => testo,
            Err(arboard::Error::ClipboardOccupied) => return None,
            Err(_) => String::new(),
        };
        self.visto = ora;
        indirizzi_supportati(&testo)
    }
}

fn numero() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

fn indirizzi_supportati(testo: &str) -> Option<String> {
    let indirizzi: Vec<&str> = testo
        .split_whitespace()
        .filter(|p| p.starts_with("https://") || p.starts_with("http://"))
        .filter(|p| trova(p).is_some())
        .collect();
    (!indirizzi.is_empty()).then(|| indirizzi.join(" "))
}

#[cfg(test)]
mod test {
    use super::indirizzi_supportati;

    #[test]
    fn solo_gli_indirizzi_dei_siti_supportati() {
        let galleria = "https://hentai-ita.io/un-aiuto-dalla-mamma-1/";
        assert_eq!(
            indirizzi_supportati(&format!("  guarda {galleria}\r\n")).as_deref(),
            Some(galleria)
        );
        assert_eq!(indirizzi_supportati("https://example.com/pagina"), None);
        assert_eq!(indirizzi_supportati("una frase qualsiasi"), None);
    }
}
