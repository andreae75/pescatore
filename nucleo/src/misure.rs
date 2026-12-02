//! Le statistiche di uno scarico, come nella finestra di Internet Download Manager:
//! quanto è stato scaricato, a che velocità, quanto manca.
//! Il totale in byte non si conosce prima (le immagini non si misurano una per una):
//! è una stima, dalla media delle immagini già scaricate.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Gli ultimi secondi su cui si calcola la velocità "di adesso".
const FINESTRA: Duration = Duration::from_secs(8);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Statistiche {
    /// Immagini della galleria.
    pub totale: usize,
    pub scaricate: usize,
    /// Già presenti da uno scarico precedente.
    pub saltate: usize,
    pub fallite: usize,
    /// Byte scaricati in questo giro.
    pub byte: u64,
    /// Stima dei byte da scaricare in tutto in questo giro (`None` finché non c'è un'immagine scaricata).
    pub byte_stimati: Option<u64>,
    /// Byte al secondo negli ultimi secondi.
    pub velocita: f64,
    pub trascorsi: Duration,
    /// Tempo che manca (`None` finché non si può stimare).
    pub mancanti: Option<Duration>,
}

impl Statistiche {
    /// Immagini già trattate, comunque siano andate.
    pub fn fatte(&self) -> usize {
        self.scaricate + self.saltate + self.fallite
    }

    /// Percentuale di immagini trattate, da 0 a 100.
    pub fn percentuale(&self) -> f64 {
        if self.totale == 0 {
            0.0
        } else {
            self.fatte() as f64 * 100.0 / self.totale as f64
        }
    }

    /// Velocità media dall'inizio.
    pub fn velocita_media(&self) -> f64 {
        let s = self.trascorsi.as_secs_f64();
        if s > 0.0 { self.byte as f64 / s } else { 0.0 }
    }
}

/// Chi tiene il conto mentre si scarica.
pub struct Misure {
    inizio: Instant,
    totale: usize,
    scaricate: usize,
    saltate: usize,
    fallite: usize,
    byte: u64,
    recenti: VecDeque<(Instant, u64)>,
}

impl Misure {
    pub fn nuove(totale: usize) -> Self {
        Misure {
            inizio: Instant::now(),
            totale,
            scaricate: 0,
            saltate: 0,
            fallite: 0,
            byte: 0,
            recenti: VecDeque::new(),
        }
    }

    pub fn scaricata(&mut self, byte: u64) {
        self.scaricate += 1;
        self.byte += byte;
        self.recenti.push_back((Instant::now(), byte));
    }

    pub fn saltata(&mut self) {
        self.saltate += 1;
    }

    pub fn fallita(&mut self) {
        self.fallite += 1;
    }

    pub fn statistiche(&mut self) -> Statistiche {
        let adesso = Instant::now();
        while self
            .recenti
            .front()
            .is_some_and(|(t, _)| adesso.duration_since(*t) > FINESTRA)
        {
            self.recenti.pop_front();
        }
        // La velocità di adesso: i byte degli ultimi secondi, sul tempo che quei secondi coprono.
        let secondi = FINESTRA
            .min(adesso.duration_since(self.inizio))
            .as_secs_f64()
            .max(0.5);
        let velocita = self.recenti.iter().map(|(_, b)| *b).sum::<u64>() as f64 / secondi;
        let trascorsi = adesso.duration_since(self.inizio);
        let fatte = self.scaricate + self.saltate + self.fallite;
        let da_fare = self.totale.saturating_sub(self.saltate);
        let byte_stimati = (self.scaricate > 0)
            .then(|| (self.byte as f64 / self.scaricate as f64 * da_fare as f64) as u64);
        // Il tempo che manca: le immagini restanti per il tempo medio di quelle non saltate
        // (pause comprese: è quello che si aspetta davvero).
        let lavorate = self.scaricate + self.fallite;
        let mancanti = (lavorate > 0).then(|| {
            let medio = trascorsi.as_secs_f64() / lavorate as f64;
            Duration::from_secs_f64(medio * self.totale.saturating_sub(fatte) as f64)
        });
        Statistiche {
            totale: self.totale,
            scaricate: self.scaricate,
            saltate: self.saltate,
            fallite: self.fallite,
            byte: self.byte,
            byte_stimati,
            velocita,
            trascorsi,
            mancanti,
        }
    }

    pub fn inizio(&self) -> Instant {
        self.inizio
    }
}

/// "820 KB", "12,4 MB", "1,25 GB" (virgola decimale, come in italiano).
pub fn formatta_byte(byte: u64) -> String {
    const KB: f64 = 1024.0;
    let b = byte as f64;
    let testo = if b < KB {
        return format!("{byte} B");
    } else if b < KB * KB {
        format!("{:.0} KB", b / KB)
    } else if b < KB * KB * KB {
        format!("{:.1} MB", b / (KB * KB))
    } else {
        format!("{:.2} GB", b / (KB * KB * KB))
    };
    testo.replace('.', ",")
}

/// "1,2 MB/s".
pub fn formatta_velocita(byte_al_secondo: f64) -> String {
    format!("{}/s", formatta_byte(byte_al_secondo.max(0.0) as u64))
}

/// "0:07", "2:35", "1:02:03".
pub fn formatta_durata(durata: Duration) -> String {
    let s = durata.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn formati() {
        assert_eq!(formatta_byte(512), "512 B");
        assert_eq!(formatta_byte(150 * 1024), "150 KB");
        assert_eq!(formatta_byte(37_017 * 1024), "36,1 MB");
        assert_eq!(formatta_byte(3 * 1024 * 1024 * 1024 / 2), "1,50 GB");
        assert_eq!(formatta_velocita(4.679 * 1024.0 * 1024.0), "4,7 MB/s");
        assert_eq!(formatta_durata(Duration::from_secs(7)), "0:07");
        assert_eq!(formatta_durata(Duration::from_secs(155)), "2:35");
        assert_eq!(formatta_durata(Duration::from_secs(3723)), "1:02:03");
    }

    #[test]
    fn conti_e_stime() {
        let mut m = Misure::nuove(10);
        let s = m.statistiche();
        assert_eq!((s.fatte(), s.byte_stimati, s.mancanti), (0, None, None));
        m.saltata();
        m.scaricata(1000);
        m.scaricata(3000);
        m.fallita();
        let s = m.statistiche();
        assert_eq!((s.scaricate, s.saltate, s.fallite, s.byte), (2, 1, 1, 4000));
        assert_eq!(s.fatte(), 4);
        assert!((s.percentuale() - 40.0).abs() < 1e-9);
        // Media 2000 byte sulle 9 immagini non saltate.
        assert_eq!(s.byte_stimati, Some(18_000));
        assert!(s.mancanti.is_some());
        assert!(s.velocita > 0.0 && s.velocita_media() > 0.0);
    }

    #[test]
    fn a_fine_scarico_non_manca_nulla() {
        let mut m = Misure::nuove(2);
        m.scaricata(10);
        m.scaricata(10);
        assert_eq!(m.statistiche().mancanti, Some(Duration::ZERO));
    }
}
