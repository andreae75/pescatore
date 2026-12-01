//! La parte di Pescatore che non dipende dalla finestra: rete, siti, scarico e impostazioni.
//! La usano la finestra GTK4 e quella WinUI 3.

pub mod impostazioni;
pub mod scarico;
pub mod siti;
pub mod sito;
pub mod web;

pub use impostazioni::Impostazioni;
pub use scarico::{Esito, Evento, Risultato, scarica};
pub use sito::Formato;
