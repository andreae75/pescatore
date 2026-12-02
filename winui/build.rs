//! Mette l'icona dentro il programma. `pescatore.ico` è ricavata da
//! `data/icons/pescatore.svg` (16–256 pixel).

fn main() {
    println!("cargo:rerun-if-changed=pescatore.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut risorse = winresource::WindowsResource::new();
    risorse.set_icon("pescatore.ico");
    // Il nome che Windows mostra in "Apri con" e in Gestione attività.
    risorse.set("FileDescription", "Pescatore");
    risorse.set("ProductName", "Pescatore");
    risorse
        .compile()
        .expect("impossibile aggiungere l'icona al programma");
}
