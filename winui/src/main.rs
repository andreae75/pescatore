//! Pescatore per Windows: finestra WinUI 3 (libreria `windows-reactor`).
//! Rete, siti e scarico stanno in `nucleo`, comune alla versione GTK4.

// Nella versione finale niente finestra nera del terminale.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod appunti;
#[cfg(windows)]
mod avviso;
#[cfg(windows)]
mod coda;
#[cfg(windows)]
mod finestra;
#[cfg(windows)]
mod icona;
#[cfg(windows)]
mod libreria;
#[cfg(windows)]
mod primopiano;
#[cfg(windows)]
mod vassoio;

#[cfg(windows)]
fn main() {
    finestra::avvia();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("pescatore-winui esiste solo per Windows.");
}
