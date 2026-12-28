//! La parte di Pescatore che non dipende dalla finestra: rete, siti, scarico e impostazioni.
//! La usano la finestra GTK4 e quella WinUI 3.

pub mod impostazioni;
pub mod misure;
pub mod registro;
pub mod scarico;
pub mod scheda;
pub mod siti;
pub mod sito;
pub mod video;
pub mod web;

pub use impostazioni::Impostazioni;
pub use misure::{Statistiche, formatta_byte, formatta_durata, formatta_velocita};
pub use scarico::{Esito, Evento, Risultato, scarica};
pub use sito::Formato;
