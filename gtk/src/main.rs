//! Pescatore per Linux: la finestra GTK4. Rete, siti e scarico stanno in `nucleo`;
//! la coda e la libreria dei fumetti sono le stesse delle finestre per Windows e Mac
//! (sono Rust puro, si prendono da `winui/src`).

#[cfg(target_os = "linux")]
#[path = "../../winui/src/coda.rs"]
mod coda;
#[cfg(target_os = "linux")]
mod finestra;
#[cfg(target_os = "linux")]
#[path = "../../winui/src/libreria.rs"]
mod libreria;

#[cfg(target_os = "linux")]
fn main() -> gtk::glib::ExitCode {
    finestra::avvia()
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("Questa è la finestra per Linux.");
}
