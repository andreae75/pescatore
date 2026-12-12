//! Pescatore per Mac: la finestra nativa AppKit. Rete, siti e scarico stanno in `nucleo`;
//! la coda e la libreria dei fumetti sono le stesse della finestra per Windows (sono Rust
//! puro, si prendono da `winui/src`); il contorno del Mac (menu, pulsanti, Finder) da `rustbox`.

#[cfg(target_os = "macos")]
mod appunti;
#[cfg(target_os = "macos")]
#[path = "../../winui/src/coda.rs"]
mod coda;
#[cfg(target_os = "macos")]
mod finestra;
#[cfg(target_os = "macos")]
mod fogli;
#[cfg(target_os = "macos")]
#[path = "../../winui/src/libreria.rs"]
mod libreria;

#[cfg(target_os = "macos")]
fn main() {
    finestra::avvia();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("pescatore-macos esiste solo per il Mac.");
}
