//! I due fogli che scendono dalla finestra: le impostazioni e i siti supportati.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSBackingStoreType, NSButton, NSColor, NSControlStateValueOff, NSControlStateValueOn,
    NSLayoutAttribute, NSPopUpButton, NSTextField, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSEdgeInsets, NSPoint, NSRect, NSSize};
use pescatore_nucleo::Formato;
use pescatore_nucleo::sito::siti;
use rustbox::mac::{self as rb, ns};

use crate::finestra::{Pescatore, con_ui};

const FORMATI: [&str; 3] = ["Automatico", "Cartella", "File CBR"];

pub struct FoglioImpostazioni {
    foglio: Retained<NSWindow>,
    cartella: Retained<NSTextField>,
    formato: Retained<NSPopUpButton>,
    cookie: Retained<NSTextField>,
}

fn foglio(mtm: MainThreadMarker, contenuto: &NSView) -> Retained<NSWindow> {
    let f = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(460.0, 300.0)),
            NSWindowStyleMask::Titled,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    unsafe { f.setReleasedWhenClosed(false) };
    let fondo = NSView::new(mtm);
    rb::aggancia(contenuto, &fondo, rb::margini(20.0));
    f.setContentView(Some(&fondo));
    f
}

/// In fondo a destra, il pulsante che chiude il foglio (anche con Invio o Esc).
fn chiudi(mtm: MainThreadMarker, d: Option<&AnyObject>, azione: objc2::runtime::Sel) -> Retained<objc2_app_kit::NSStackView> {
    let p = rb::pulsante(mtm, "Chiudi", None, d, azione);
    p.setKeyEquivalent(&ns("\r"));
    let fila = rb::pila(mtm, false, 0.0);
    fila.addArrangedSubview(&rb::molla(mtm));
    fila.addArrangedSubview(&p);
    fila
}

fn titolo(mtm: MainThreadMarker, testo: &str) -> Retained<NSTextField> {
    rb::grassetto(mtm, testo, 13.0)
}

fn spiegazione(mtm: MainThreadMarker, testo: &str) -> Retained<NSTextField> {
    let e = rb::etichetta_a_capo(mtm, testo, 400.0);
    e.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(11.0)));
    e.setTextColor(Some(&NSColor::secondaryLabelColor()));
    e
}

pub fn apri_impostazioni(p: &Pescatore) {
    let mtm = p.mtm();
    let d: Option<&AnyObject> = Some(p);
    let Some(imp) = con_ui(|ui| ui.impostazioni.clone()) else { return };

    let pila = rb::pila(mtm, true, 8.0);
    pila.setAlignment(NSLayoutAttribute::Leading);

    let primo = unsafe {
        NSButton::checkboxWithTitle_target_action(&ns("Sempre in primo piano"), d, Some(sel!(primoPiano:)), mtm)
    };
    primo.setState(if imp.in_primo_piano { NSControlStateValueOn } else { NSControlStateValueOff });
    pila.addArrangedSubview(&primo);
    pila.addArrangedSubview(&spiegazione(mtm, "La finestra resta sopra le altre."));

    pila.addArrangedSubview(&titolo(mtm, "Cartella di salvataggio"));
    let cartella = NSTextField::new(mtm);
    cartella.setStringValue(&ns(&imp.cartella.display().to_string()));
    let fila = rb::pila(mtm, false, 6.0);
    fila.addArrangedSubview(&cartella);
    fila.addArrangedSubview(&rb::pulsante(mtm, "Sfoglia…", None, d, sel!(sfoglia:)));
    pila.addArrangedSubview(&fila);
    rb::misura(&cartella, Some(320.0), None);

    pila.addArrangedSubview(&titolo(mtm, "Formato"));
    let formato = NSPopUpButton::new(mtm);
    for f in FORMATI {
        formato.addItemWithTitle(&ns(f));
    }
    formato.selectItemAtIndex(match imp.formato {
        None => 0,
        Some(Formato::Cartella) => 1,
        Some(Formato::Cbr) => 2,
    });
    pila.addArrangedSubview(&formato);
    pila.addArrangedSubview(&spiegazione(
        mtm,
        "Automatico: 4chan e freexcafe in una cartella, gli altri siti in un file CBR.",
    ));

    pila.addArrangedSubview(&titolo(mtm, "Cookie di e-hentai (facoltativo)"));
    let cookie = NSTextField::new(mtm);
    cookie.setStringValue(&ns(imp.cookie_ehentai.as_deref().unwrap_or("")));
    cookie.setPlaceholderString(Some(&ns("ipb_member_id=…; ipb_pass_hash=…; sk=…")));
    rb::misura(&cookie, Some(420.0), None);
    pila.addArrangedSubview(&cookie);
    pila.addArrangedSubview(&spiegazione(mtm, "Restano solo in questo Mac, nel file delle impostazioni."));

    let fine = chiudi(mtm, d, sel!(chiudiImpostazioni:));
    pila.addArrangedSubview(&fine);
    rb::stessa_larghezza(&fine, &pila);

    let f = foglio(mtm, &pila);
    con_ui(|ui| {
        ui.finestra.beginSheet_completionHandler(&f, None);
        ui.foglio_impostazioni = Some(FoglioImpostazioni {
            foglio: f,
            cartella,
            formato,
            cookie,
        });
    });
}

/// Legge i campi, salva e chiude.
pub fn chiudi_impostazioni() {
    con_ui(|ui| {
        let Some(fi) = ui.foglio_impostazioni.take() else { return };
        let cartella = fi.cartella.stringValue().to_string();
        let cartella_prima = ui.impostazioni.cartella.clone();
        if !cartella.trim().is_empty() {
            ui.impostazioni.cartella = cartella.trim().into();
        }
        ui.impostazioni.formato = match fi.formato.indexOfSelectedItem() {
            1 => Some(Formato::Cartella),
            2 => Some(Formato::Cbr),
            _ => None,
        };
        ui.impostazioni.cookie_ehentai =
            Some(fi.cookie.stringValue().to_string().trim().to_string()).filter(|c| !c.is_empty());
        ui.impostazioni.salva();
        if ui.impostazioni.cartella != cartella_prima {
            ui.cartella_cambiata();
        }
        ui.finestra.endSheet(&fi.foglio);
        fi.foglio.orderOut(None);
    });
}

/// «Sfoglia…»: la scelta della cartella finisce nel campo (si salva alla chiusura).
pub fn sfoglia(mtm: MainThreadMarker) {
    if let Some(c) = rb::scegli_cartella(mtm, "Cartella di salvataggio") {
        con_ui(|ui| {
            if let Some(fi) = &ui.foglio_impostazioni {
                fi.cartella.setStringValue(&ns(&c.display().to_string()));
            }
        });
    }
}

/// L'elenco dei siti che sappiamo leggere, ognuno con il suo collegamento.
pub fn apri_siti(p: &Pescatore) {
    let mtm = p.mtm();
    let d: Option<&AnyObject> = Some(p);
    let pila = rb::pila(mtm, true, 2.0);
    pila.setAlignment(NSLayoutAttribute::Leading);
    pila.addArrangedSubview(&rb::grassetto(mtm, "Siti supportati", 15.0));
    for (i, s) in siti().iter().enumerate() {
        let voce = rb::pila(mtm, true, 1.0);
        voce.setAlignment(NSLayoutAttribute::Leading);
        voce.setEdgeInsets(NSEdgeInsets { top: 8.0, left: 0.0, bottom: 0.0, right: 0.0 });
        voce.addArrangedSubview(&rb::grassetto(mtm, s.nome(), 13.0));
        voce.addArrangedSubview(&rb::etichetta(mtm, s.cosa_scarica()));
        let link = rb::pulsante(mtm, s.indirizzo(), None, d, sel!(apriSito:));
        link.setBordered(false);
        link.setTag(i as isize);
        link.setContentTintColor(Some(&NSColor::linkColor()));
        voce.addArrangedSubview(&link);
        let esempio = spiegazione(mtm, &format!("Esempio: {}", s.esempio()));
        esempio.setSelectable(true);
        voce.addArrangedSubview(&esempio);
        pila.addArrangedSubview(&voce);
    }
    let fine = chiudi(mtm, d, sel!(chiudiSiti:));
    pila.addArrangedSubview(&fine);
    rb::stessa_larghezza(&fine, &pila);
    let f = foglio(mtm, &pila);
    con_ui(|ui| {
        ui.finestra.beginSheet_completionHandler(&f, None);
        ui.foglio_siti = Some(f);
    });
}

pub fn chiudi_siti() {
    con_ui(|ui| {
        if let Some(f) = ui.foglio_siti.take() {
            ui.finestra.endSheet(&f);
            f.orderOut(None);
        }
    });
}
