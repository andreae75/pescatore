//! La finestra: indirizzo in alto, coda degli scarichi al centro, cartella e impostazioni in fondo.
//! Come su Windows, ogni quarto di secondo si legge una fotografia della coda: le schede si
//! ricostruiscono solo quando cambia qualcosa di grosso (uno nuovo, uno finito), altrimenti
//! si aggiornano scritte e barre al loro posto.

use std::cell::RefCell;
use std::path::Path;
use std::sync::Arc;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationDelegate, NSBackingStoreType, NSButton, NSColor, NSImage,
    NSImageScaling, NSImageView, NSLayoutAttribute, NSLayoutConstraintOrientation,
    NSProgressIndicator, NSProgressIndicatorStyle, NSScrollView, NSSegmentSwitchTracking,
    NSSegmentedControl, NSStackView, NSStackViewDistribution, NSTextField, NSView, NSWindow,
    NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSArray, NSData, NSEdgeInsets, NSNotification, NSPoint, NSRect, NSSize};
use pescatore_nucleo::{Impostazioni, formatta_byte, formatta_durata, formatta_velocita};
use rustbox::mac::{self as rb, Barra, Riquadro, Voce, ns};

use crate::appunti::Appunti;
use crate::coda::{Coda, Scarico, Stato};
use crate::fogli::{self, FoglioImpostazioni};
use crate::libreria::{self, Fumetto};

/// Una scheda della coda, con le parti che cambiano a ogni giro.
struct Scheda {
    id: u64,
    dettaglio: Retained<NSTextField>,
    cifre: Retained<NSTextField>,
    barra: Retained<NSProgressIndicator>,
}

pub struct Ui {
    pub finestra: Retained<NSWindow>,
    pub destinatario: Retained<Pescatore>,
    indirizzo: Retained<NSTextField>,
    errore: Retained<NSTextField>,
    viste: Retained<NSSegmentedControl>,
    comandi: Retained<NSStackView>,
    firma_comandi: Vec<usize>,
    scorrimento: Retained<NSScrollView>,
    elenco: Retained<NSStackView>,
    cartella: Retained<NSButton>,
    schede: Vec<Scheda>,
    /// Cosa c'è nell'elenco: quando cambia, le schede si rifanno.
    firma: Vec<(u64, u8, bool, bool)>,
    colonne: usize,
    coda: Coda,
    scarichi: Vec<Scarico>,
    ferma: bool,
    /// Si vede la griglia dei completati invece della coda.
    completati: bool,
    /// `None` finché la prima lettura non è finita.
    libreria: Option<Vec<Fumetto>>,
    finiti: usize,
    pub impostazioni: Impostazioni,
    appunti: Appunti,
    pub foglio_impostazioni: Option<FoglioImpostazioni>,
    pub foglio_siti: Option<Retained<NSWindow>>,
}

thread_local! {
    pub static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
}

/// Fa qualcosa con la finestra, se c'è.
pub fn con_ui<R>(f: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    UI.with_borrow_mut(|u| u.as_mut().map(f))
}

fn tipo(s: &Stato) -> u8 {
    match s {
        Stato::InAttesa => 0,
        Stato::InCorso => 1,
        Stato::InPausa => 2,
        Stato::Finito(_) => 3,
        Stato::ConErrori(..) => 4,
        Stato::Annullato => 5,
        Stato::Fallito(_) => 6,
    }
}

fn attivo(s: &Stato) -> bool {
    matches!(s, Stato::InAttesa | Stato::InCorso)
}

/// La riga sotto il titolo, e se va mostrata in rosso.
fn dettaglio(s: &Scarico) -> (String, bool) {
    let testo = match &s.stato {
        Stato::InAttesa => "in attesa".to_string(),
        Stato::InPausa if s.totale > 0 => format!("in pausa · {} di {} pagine", s.fatte, s.totale),
        Stato::InPausa => "in pausa".to_string(),
        Stato::InCorso if s.totale == 0 => {
            if s.messaggio.is_empty() {
                "leggo la pagina…".into()
            } else {
                s.messaggio.clone()
            }
        }
        Stato::InCorso if !s.messaggio.is_empty() => s.messaggio.clone(),
        Stato::InCorso => "scarico in corso".to_string(),
        Stato::Finito(p) => format!(
            "{} pagine · {} in {} · {}",
            s.totale,
            formatta_byte(s.statistiche.byte),
            formatta_durata(s.statistiche.trascorsi),
            p.file_name().unwrap_or_default().to_string_lossy()
        ),
        Stato::ConErrori(_, n) => format!("{n} immagini mancanti: la cartella resta, puoi riprovare"),
        Stato::Annullato => "annullato".into(),
        Stato::Fallito(e) => e.clone(),
    };
    let male = matches!(s.stato, Stato::ConErrori(..) | Stato::Fallito(_));
    (format!("{} · {testo}", s.sito), male)
}

/// Le cifre dello scarico in corso.
fn cifre(s: &Scarico) -> Option<String> {
    let st = &s.statistiche;
    (s.stato == Stato::InCorso && st.totale > 0).then(|| {
        let manca = st.mancanti.map_or("…".to_string(), formatta_durata);
        format!(
            "{} di {} pagine · {} · {} · mancano {manca}",
            st.fatte(),
            st.totale,
            formatta_byte(st.byte),
            formatta_velocita(st.velocita)
        )
    })
}

fn immagine_da(byte: &Arc<[u8]>) -> Option<Retained<NSImage>> {
    NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(byte))
}

/// Il riquadro della copertina: la prima pagina, o un'icona che dice lo stato.
fn copertina(mtm: MainThreadMarker, byte: Option<&Arc<[u8]>>, stato: Option<&Stato>, larga: f64, alta: f64) -> Retained<NSImageView> {
    let v = NSImageView::new(mtm);
    rb::misura(&v, Some(larga), Some(alta));
    match byte.and_then(immagine_da) {
        Some(i) => {
            v.setImage(Some(&i));
            v.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
        }
        None => {
            let (nome, colore) = match stato {
                Some(Stato::InAttesa) => ("clock", NSColor::secondaryLabelColor()),
                Some(Stato::InCorso) => ("arrow.down.circle", NSColor::systemBlueColor()),
                Some(Stato::InPausa) => ("pause.circle", NSColor::systemOrangeColor()),
                Some(Stato::Finito(_)) => ("checkmark.circle", NSColor::systemGreenColor()),
                Some(Stato::ConErrori(..) | Stato::Fallito(_)) => {
                    ("exclamationmark.triangle", NSColor::systemRedColor())
                }
                Some(Stato::Annullato) => ("xmark.circle", NSColor::secondaryLabelColor()),
                None => ("photo.on.rectangle", NSColor::secondaryLabelColor()),
            };
            if let Some(i) = rb::simbolo(nome, "") {
                v.setImage(Some(&i));
            }
            v.setContentTintColor(Some(&colore));
            v.setImageScaling(NSImageScaling::ScaleNone);
        }
    }
    v
}

impl Ui {
    fn dest(&self) -> &AnyObject {
        &self.destinatario
    }

    fn mtm(&self) -> MainThreadMarker {
        self.destinatario.mtm()
    }

    /// Mette in coda gli indirizzi scritti nella barra (anche più di uno).
    pub fn pesca(&mut self) {
        let testo = self.indirizzo.stringValue().to_string();
        let mut ok = false;
        let mut errori = Vec::new();
        for pezzo in testo.split_whitespace() {
            match self.coda.aggiungi(pezzo, &self.impostazioni) {
                Ok(()) => ok = true,
                Err(e) => errori.push(e),
            }
        }
        if ok {
            self.indirizzo.setStringValue(&ns(""));
        }
        self.mostra_errore((!errori.is_empty()).then(|| errori.join("\n")));
        self.aggiorna();
    }

    fn mostra_errore(&self, errore: Option<String>) {
        self.errore.setStringValue(&ns(errore.as_deref().unwrap_or("")));
        self.errore.setHidden(errore.is_none());
    }

    pub fn coda(&self) -> &Coda {
        &self.coda
    }

    pub fn scarico(&self, id: u64) -> Option<&Scarico> {
        self.scarichi.iter().find(|s| s.id == id)
    }

    pub fn fumetto(&self, i: usize) -> Option<&Fumetto> {
        self.libreria.iter().flatten().nth(i)
    }

    pub fn mostra_completati(&mut self, si: bool) {
        self.completati = si;
        self.viste.setSelectedSegment(si as isize);
        if si {
            self.carica_libreria();
        }
        self.firma.clear();
        self.aggiorna();
    }

    /// Rilegge in sottofondo i fumetti nella cartella di salvataggio.
    fn carica_libreria(&self) {
        let cartella = self.impostazioni.cartella.clone();
        std::thread::spawn(move || {
            let l = libreria::leggi(&cartella);
            rb::sul_principale(move || {
                con_ui(|ui| {
                    ui.libreria = Some(l);
                    ui.firma.clear();
                    ui.aggiorna();
                });
            });
        });
    }

    pub fn cartella_cambiata(&mut self) {
        self.cartella
            .setTitle(&ns(&self.impostazioni.cartella.display().to_string()));
        self.libreria = None;
        if self.completati {
            self.carica_libreria();
        }
    }

    pub fn primo_piano(&self, si: bool) {
        self.finestra.setLevel(if si { 3 } else { 0 });
    }

    /// Ogni quarto di secondo: appunti, fotografia della coda, schede.
    fn giro(&mut self) {
        if let Some(indirizzi) = self.appunti.novita() {
            self.indirizzo.setStringValue(&ns(&indirizzi));
            self.mostra_errore(None);
        }
        self.aggiorna();
    }

    fn aggiorna(&mut self) {
        (self.scarichi, self.ferma) = self.coda.foto();
        let finiti = self
            .scarichi
            .iter()
            .filter(|s| matches!(s.stato, Stato::Finito(_)))
            .count();
        if finiti > self.finiti && self.completati {
            self.carica_libreria();
        }
        self.finiti = finiti;

        let percento = self
            .scarichi
            .iter()
            .find(|s| s.stato == Stato::InCorso && s.totale > 0)
            .map(|s| s.fatte * 100 / s.totale);
        self.finestra.setTitle(&ns(&match percento {
            Some(p) => format!("Pescatore · {p}%"),
            None => "Pescatore".into(),
        }));

        let conta = |f: fn(&Stato) -> bool| self.scarichi.iter().filter(|s| f(&s.stato)).count();
        let in_attesa = conta(|s| *s == Stato::InAttesa);
        let in_corso = conta(|s| *s == Stato::InCorso);
        let in_pausa = conta(|s| *s == Stato::InPausa);
        let completati = conta(|s| matches!(s, Stato::Finito(_)));
        let attivi = in_attesa + in_corso + in_pausa;
        let coda = if attivi > 0 { format!("Coda ({attivi})") } else { "Coda".into() };
        self.viste.setLabel_forSegment(&ns(&coda), 0);

        let firma_comandi = vec![
            self.completati as usize,
            self.ferma as usize,
            in_attesa.min(1),
            in_corso.min(1),
            in_pausa.min(1),
            completati,
        ];
        if firma_comandi != self.firma_comandi {
            self.firma_comandi = firma_comandi;
            self.rifai_comandi(in_attesa, in_corso, in_pausa, completati);
        }

        if self.completati {
            let larga = self.scorrimento.contentSize().width;
            let colonne = ((larga / 144.0).floor() as usize).max(1);
            let firma = vec![(colonne as u64, 9, self.libreria.is_some(), false)];
            if firma != self.firma {
                self.firma = firma;
                self.colonne = colonne;
                self.rifai_griglia();
            }
            return;
        }

        let firma: Vec<_> = self
            .scarichi
            .iter()
            .map(|s| {
                (
                    s.id,
                    tipo(&s.stato),
                    s.log.is_some() && !attivo(&s.stato),
                    s.copertina.is_some(),
                )
            })
            .collect();
        if firma != self.firma {
            self.firma = firma;
            self.rifai_schede();
            return;
        }
        for (scheda, s) in self.schede.iter().zip(&self.scarichi) {
            debug_assert_eq!(scheda.id, s.id);
            aggiorna_scheda(scheda, s);
        }
    }

    fn rifai_comandi(&self, in_attesa: usize, in_corso: usize, in_pausa: usize, completati: usize) {
        let mtm = self.mtm();
        rb::svuota(&self.comandi);
        if self.completati {
            return;
        }
        let d = Some(self.dest());
        let aggiungi = |testo: &str, icona: &str, azione| {
            let p = rb::pulsante(mtm, testo, Some(icona), d, azione);
            p.setBordered(false);
            self.comandi.addArrangedSubview(&p);
        };
        if self.ferma || (in_pausa > 0 && in_corso == 0) {
            aggiungi("Riprendi tutto", "play.fill", sel!(riprendiTutto:));
        } else if in_corso + in_attesa > 0 {
            aggiungi("Pausa tutto", "pause.fill", sel!(pausaTutto:));
        }
        if in_corso > 0 && in_attesa > 0 {
            aggiungi("Salta", "forward.end.fill", sel!(salta:));
        }
        if completati > 0 {
            aggiungi(&format!("Togli completati ({completati})"), "xmark.bin", sel!(togliCompletati:));
        }
    }

    /// Quando non c'è niente da mostrare: un invito, non un elenco vuoto.
    fn vuoto(&self, titolo: &str, spiegazione: &str) {
        let mtm = self.mtm();
        let p = rb::pila(mtm, true, 6.0);
        p.setAlignment(NSLayoutAttribute::CenterX);
        p.setEdgeInsets(NSEdgeInsets { top: 48.0, left: 0.0, bottom: 0.0, right: 0.0 });
        p.addArrangedSubview(&rb::grassetto(mtm, titolo, 20.0));
        let s = rb::etichetta_a_capo(mtm, spiegazione, 380.0);
        s.setTextColor(Some(&NSColor::secondaryLabelColor()));
        s.setAlignment(objc2_app_kit::NSTextAlignment::Center);
        p.addArrangedSubview(&s);
        self.elenco.addArrangedSubview(&p);
        rb::stessa_larghezza(&p, &self.elenco);
    }

    fn rifai_schede(&mut self) {
        let mtm = self.mtm();
        rb::svuota(&self.elenco);
        self.schede.clear();
        if self.scarichi.is_empty() {
            self.vuoto(
                "Nessuno scarico",
                "Copia l'indirizzo di una galleria: Pescatore lo mette qui sopra da solo.",
            );
            return;
        }
        let scarichi = self.scarichi.clone();
        for s in &scarichi {
            let (riquadro, scheda) = self.nuova_scheda(mtm, s);
            self.elenco.addArrangedSubview(&riquadro);
            rb::stessa_larghezza(&riquadro, &self.elenco);
            aggiorna_scheda(&scheda, s);
            self.schede.push(scheda);
        }
    }

    fn nuova_scheda(&self, mtm: MainThreadMarker, s: &Scarico) -> (Retained<Riquadro>, Scheda) {
        let r = Riquadro::new(mtm);
        r.setAlignment(NSLayoutAttribute::CenterY);
        // La colonna del testo prende tutto lo spazio libero: la scheda è larga come la finestra
        // anche quando i testi sono corti (uno scarico appena partito).
        r.setDistribution(NSStackViewDistribution::Fill);

        let centro = rb::pila(mtm, true, 2.0);
        centro.setAlignment(NSLayoutAttribute::Leading);
        centro.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
        let nome = if s.titolo.is_empty() { &s.url } else { &s.titolo };
        let titolo = rb::grassetto(mtm, nome, 15.0);
        titolo.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingTail);
        titolo.setContentCompressionResistancePriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
        centro.addArrangedSubview(&titolo);
        let dettaglio = rb::nota(mtm, "");
        let cifre = rb::nota(mtm, "");
        for e in [&dettaglio, &cifre] {
            e.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingMiddle);
            e.setContentCompressionResistancePriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
        }
        let barra = NSProgressIndicator::new(mtm);
        barra.setStyle(NSProgressIndicatorStyle::Bar);
        centro.addArrangedSubview(&dettaglio);
        centro.addArrangedSubview(&cifre);
        centro.addArrangedSubview(&barra);
        rb::stessa_larghezza(&barra, &centro);

        let id = s.id as isize;
        let d = Some(self.dest());
        let pulsante = |icona: &str, descrizione: &str, azione| rb::pulsante_icona(mtm, icona, descrizione, d, azione, id);
        let mut azioni: Vec<Retained<NSButton>> = Vec::new();
        if s.log.is_some() && !attivo(&s.stato) {
            azioni.push(pulsante("doc.text", "Apri il log", sel!(log:)));
        }
        match &s.stato {
            Stato::InCorso => {
                azioni.push(pulsante("pause.fill", "Pausa", sel!(pausa:)));
                azioni.push(pulsante("xmark", "Annulla", sel!(annulla:)));
            }
            Stato::InAttesa | Stato::InPausa => {
                azioni.push(pulsante("chevron.up", "Sposta su", sel!(su:)));
                azioni.push(pulsante("chevron.down", "Sposta giù", sel!(giu:)));
                if s.stato == Stato::InPausa {
                    azioni.push(pulsante("play.fill", "Riprendi", sel!(riprendi:)));
                } else {
                    azioni.push(pulsante("pause.fill", "Pausa", sel!(pausa:)));
                }
                azioni.push(pulsante("xmark", "Annulla", sel!(annulla:)));
            }
            Stato::Finito(_) => {
                azioni.push(pulsante("book", "Leggi", sel!(leggi:)));
                azioni.push(pulsante("folder", "Mostra nel Finder", sel!(mostra:)));
                azioni.push(pulsante("minus.circle", "Togli dall'elenco", sel!(togli:)));
            }
            _ => {
                azioni.push(pulsante("arrow.clockwise", "Riprova", sel!(riprova:)));
                azioni.push(pulsante("minus.circle", "Togli dall'elenco", sel!(togli:)));
            }
        }
        let fila = rb::pila(mtm, false, 2.0);
        for a in &azioni {
            fila.addArrangedSubview(a);
        }

        r.addArrangedSubview(&copertina(mtm, s.copertina.as_ref(), Some(&s.stato), 48.0, 64.0));
        r.addArrangedSubview(&centro);
        r.addArrangedSubview(&fila);
        (
            r,
            Scheda {
                id: s.id,
                dettaglio,
                cifre,
                barra,
            },
        )
    }

    /// La griglia delle copertine dei fumetti già scaricati.
    fn rifai_griglia(&mut self) {
        let mtm = self.mtm();
        rb::svuota(&self.elenco);
        self.schede.clear();
        let Some(libreria) = &self.libreria else {
            let ruota = NSProgressIndicator::new(mtm);
            ruota.setStyle(NSProgressIndicatorStyle::Spinning);
            unsafe { ruota.startAnimation(None) };
            let p = rb::pila(mtm, true, 0.0);
            p.setAlignment(NSLayoutAttribute::CenterX);
            p.setEdgeInsets(NSEdgeInsets { top: 48.0, left: 0.0, bottom: 0.0, right: 0.0 });
            p.addArrangedSubview(&ruota);
            self.elenco.addArrangedSubview(&p);
            rb::stessa_larghezza(&p, &self.elenco);
            return;
        };
        if libreria.is_empty() {
            self.vuoto(
                "Ancora nessun fumetto",
                "Quelli scaricati nella cartella di salvataggio compaiono qui.",
            );
            return;
        }
        let d = Some(self.dest());
        for (r, riga) in libreria.chunks(self.colonne).enumerate() {
            let fila = rb::pila(mtm, false, 20.0);
            fila.setAlignment(NSLayoutAttribute::Top);
            for (c, f) in riga.iter().enumerate() {
                let i = (r * self.colonne + c) as isize;
                let cella = rb::pila(mtm, true, 6.0);
                cella.setAlignment(NSLayoutAttribute::Leading);
                let immagine = f
                    .copertina
                    .as_ref()
                    .and_then(immagine_da)
                    .or_else(|| rb::simbolo("photo.on.rectangle", &f.titolo))
                    .unwrap_or_else(NSImage::new);
                let p = unsafe { NSButton::buttonWithImage_target_action(&immagine, d, Some(sel!(apriFumetto:)), mtm) };
                p.setBordered(false);
                p.setTag(i);
                p.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
                p.setToolTip(Some(&ns(&f.percorso.display().to_string())));
                rb::misura(&p, Some(124.0), Some(172.0));
                let titolo = rb::etichetta_a_capo(mtm, &f.titolo, 124.0);
                titolo.setMaximumNumberOfLines(2);
                titolo.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(12.0)));
                rb::misura(&titolo, Some(124.0), None);
                cella.addArrangedSubview(&p);
                cella.addArrangedSubview(&titolo);
                fila.addArrangedSubview(&cella);
            }
            self.elenco.addArrangedSubview(&fila);
        }
    }
}

fn aggiorna_scheda(scheda: &Scheda, s: &Scarico) {
    let (testo, male) = dettaglio(s);
    scheda.dettaglio.setStringValue(&ns(&testo));
    scheda.dettaglio.setTextColor(Some(&*if male {
        NSColor::systemRedColor()
    } else {
        NSColor::secondaryLabelColor()
    }));
    let c = cifre(s);
    scheda.cifre.setHidden(c.is_none());
    scheda.cifre.setStringValue(&ns(&c.unwrap_or_default()));
    let in_corso = s.stato == Stato::InCorso;
    scheda.barra.setHidden(!in_corso);
    if in_corso {
        let indeterminata = s.totale == 0;
        if scheda.barra.isIndeterminate() != indeterminata {
            scheda.barra.setIndeterminate(indeterminata);
        }
        if indeterminata {
            unsafe { scheda.barra.startAnimation(None) };
        } else {
            scheda.barra.setMaxValue(s.totale as f64);
            scheda.barra.setDoubleValue(s.fatte as f64);
        }
    }
}

/// Apre il fumetto in Retino, se c'è tra le app di Rustbox; senza Retino lo mostra nel Finder.
fn leggi(percorso: &Path) {
    match rb::app_di_rustbox("Retino") {
        Some(retino) => rb::apri_con(&retino, percorso),
        None => rb::mostra_nel_finder(percorso),
    }
}

define_class!(
    /// Il delegato dell'applicazione e il destinatario di tutti i comandi della finestra.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "PescatoreMac"]
    pub struct Pescatore;

    unsafe impl NSObjectProtocol for Pescatore {}

    unsafe impl NSApplicationDelegate for Pescatore {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn avviata(&self, _: &NSNotification) {
            crea_finestra(self);
            NSApplication::sharedApplication(self.mtm()).activate();
        }

        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn chiudi_con_finestra(&self, _: &NSApplication) -> bool {
            true
        }
    }

    impl Pescatore {
        #[unsafe(method(giro:))]
        fn giro(&self, _: Option<&AnyObject>) {
            con_ui(Ui::giro);
        }

        #[unsafe(method(pesca:))]
        fn pesca(&self, _: Option<&AnyObject>) {
            con_ui(Ui::pesca);
        }

        #[unsafe(method(vista:))]
        fn vista(&self, mittente: Option<&AnyObject>) {
            let scelto: isize = match mittente {
                Some(m) => unsafe { msg_send![m, selectedSegment] },
                None => 0,
            };
            con_ui(|ui| ui.mostra_completati(scelto == 1));
        }

        #[unsafe(method(mostraCoda:))]
        fn mostra_coda(&self, _: Option<&AnyObject>) {
            con_ui(|ui| ui.mostra_completati(false));
        }

        #[unsafe(method(mostraCompletati:))]
        fn mostra_completati(&self, _: Option<&AnyObject>) {
            con_ui(|ui| ui.mostra_completati(true));
        }

        #[unsafe(method(pausaTutto:))]
        fn pausa_tutto(&self, _: Option<&AnyObject>) {
            con_ui(|ui| ui.coda().pausa_tutto());
        }

        #[unsafe(method(riprendiTutto:))]
        fn riprendi_tutto(&self, _: Option<&AnyObject>) {
            con_ui(|ui| ui.coda().riprendi_tutto());
        }

        #[unsafe(method(salta:))]
        fn salta(&self, _: Option<&AnyObject>) {
            con_ui(|ui| ui.coda().salta());
        }

        #[unsafe(method(togliCompletati:))]
        fn togli_completati(&self, _: Option<&AnyObject>) {
            con_ui(|ui| {
                ui.coda().togli_completati();
                ui.aggiorna();
            });
        }

        #[unsafe(method(pausa:))]
        fn pausa(&self, m: Option<&AnyObject>) {
            let id = rb::etichetta_di(m) as u64;
            con_ui(|ui| ui.coda().pausa(id));
        }

        #[unsafe(method(riprendi:))]
        fn riprendi(&self, m: Option<&AnyObject>) {
            let id = rb::etichetta_di(m) as u64;
            con_ui(|ui| ui.coda().riprendi(id));
        }

        #[unsafe(method(annulla:))]
        fn annulla(&self, m: Option<&AnyObject>) {
            let id = rb::etichetta_di(m) as u64;
            con_ui(|ui| ui.coda().annulla(id));
        }

        #[unsafe(method(su:))]
        fn su(&self, m: Option<&AnyObject>) {
            let id = rb::etichetta_di(m) as u64;
            con_ui(|ui| {
                ui.coda().sposta(id, true);
                ui.aggiorna();
            });
        }

        #[unsafe(method(giu:))]
        fn giu(&self, m: Option<&AnyObject>) {
            let id = rb::etichetta_di(m) as u64;
            con_ui(|ui| {
                ui.coda().sposta(id, false);
                ui.aggiorna();
            });
        }

        #[unsafe(method(riprova:))]
        fn riprova(&self, m: Option<&AnyObject>) {
            let id = rb::etichetta_di(m) as u64;
            con_ui(|ui| ui.coda().riprova(id));
        }

        #[unsafe(method(togli:))]
        fn togli(&self, m: Option<&AnyObject>) {
            let id = rb::etichetta_di(m) as u64;
            con_ui(|ui| {
                ui.coda().rimuovi(id);
                ui.aggiorna();
            });
        }

        #[unsafe(method(leggi:))]
        fn leggi(&self, m: Option<&AnyObject>) {
            let id = rb::etichetta_di(m) as u64;
            if let Some(Some(Stato::Finito(p))) = con_ui(|ui| ui.scarico(id).map(|s| s.stato.clone())) {
                leggi(&p);
            }
        }

        #[unsafe(method(mostra:))]
        fn mostra(&self, m: Option<&AnyObject>) {
            let id = rb::etichetta_di(m) as u64;
            if let Some(Some(Stato::Finito(p))) = con_ui(|ui| ui.scarico(id).map(|s| s.stato.clone())) {
                rb::mostra_nel_finder(&p);
            }
        }

        #[unsafe(method(log:))]
        fn log(&self, m: Option<&AnyObject>) {
            let id = rb::etichetta_di(m) as u64;
            if let Some(Some(p)) = con_ui(|ui| ui.scarico(id).and_then(|s| s.log.clone())) {
                rb::apri_come_testo(&p);
            }
        }

        #[unsafe(method(apriFumetto:))]
        fn apri_fumetto(&self, m: Option<&AnyObject>) {
            let i = rb::etichetta_di(m) as usize;
            if let Some(Some(p)) = con_ui(|ui| ui.fumetto(i).map(|f| f.percorso.clone())) {
                leggi(&p);
            }
        }

        #[unsafe(method(apriCartella:))]
        fn apri_cartella(&self, _: Option<&AnyObject>) {
            if let Some(c) = con_ui(|ui| ui.impostazioni.cartella.clone()) {
                let _ = std::fs::create_dir_all(&c);
                rb::mostra_nel_finder(&c);
            }
        }

        #[unsafe(method(impostazioni:))]
        fn impostazioni(&self, _: Option<&AnyObject>) {
            fogli::apri_impostazioni(self);
        }

        #[unsafe(method(chiudiImpostazioni:))]
        fn chiudi_impostazioni(&self, _: Option<&AnyObject>) {
            fogli::chiudi_impostazioni();
        }

        #[unsafe(method(sfoglia:))]
        fn sfoglia(&self, _: Option<&AnyObject>) {
            fogli::sfoglia(self.mtm());
        }

        #[unsafe(method(primoPiano:))]
        fn primo_piano(&self, m: Option<&AnyObject>) {
            let acceso: isize = match m {
                Some(m) => unsafe { msg_send![m, state] },
                None => 0,
            };
            con_ui(|ui| {
                ui.impostazioni.in_primo_piano = acceso != 0;
                ui.primo_piano(acceso != 0);
                ui.impostazioni.salva();
            });
        }

        #[unsafe(method(siti:))]
        fn siti(&self, _: Option<&AnyObject>) {
            fogli::apri_siti(self);
        }

        #[unsafe(method(chiudiSiti:))]
        fn chiudi_siti(&self, _: Option<&AnyObject>) {
            fogli::chiudi_siti();
        }

        #[unsafe(method(apriSito:))]
        fn apri_sito(&self, m: Option<&AnyObject>) {
            let i = rb::etichetta_di(m) as usize;
            if let Some(s) = pescatore_nucleo::sito::siti().get(i) {
                rb::apri_indirizzo(s.indirizzo());
            }
        }
    }
);

impl Pescatore {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

fn crea_finestra(p: &Pescatore) {
    let mtm = p.mtm();
    let d: Option<&AnyObject> = Some(p);
    let cornice = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(660.0, 640.0));
    let finestra = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            cornice,
            NSWindowStyleMask::Titled
                | NSWindowStyleMask::Closable
                | NSWindowStyleMask::Miniaturizable
                | NSWindowStyleMask::Resizable,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    unsafe { finestra.setReleasedWhenClosed(false) };
    finestra.setTitle(&ns("Pescatore"));
    finestra.setContentMinSize(NSSize::new(520.0, 420.0));
    finestra.center();
    finestra.setFrameAutosaveName(&ns("Pescatore"));

    // In alto: l'indirizzo e «Pesca».
    let indirizzo = NSTextField::new(mtm);
    indirizzo.setPlaceholderString(Some(&ns("Incolla l'indirizzo di una galleria o di un thread")));
    indirizzo.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
    let pesca = rb::pulsante(mtm, "Pesca", Some("arrow.down.circle"), d, sel!(pesca:));
    pesca.setKeyEquivalent(&ns("\r"));
    let in_alto = rb::pila(mtm, false, 8.0);
    in_alto.addArrangedSubview(&indirizzo);
    in_alto.addArrangedSubview(&pesca);

    let errore = rb::etichetta_a_capo(mtm, "", 600.0);
    errore.setTextColor(Some(&NSColor::systemRedColor()));
    errore.setHidden(true);

    // Coda / Completati e i comandi di tutta la coda.
    let titoli = NSArray::from_retained_slice(&[ns("Coda"), ns("Completati")]);
    let viste = unsafe {
        NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
            &titoli,
            NSSegmentSwitchTracking::SelectOne,
            d,
            Some(sel!(vista:)),
            mtm,
        )
    };
    viste.setSelectedSegment(0);
    let comandi = rb::pila(mtm, false, 4.0);
    let schede = rb::pila(mtm, false, 8.0);
    schede.addArrangedSubview(&viste);
    schede.addArrangedSubview(&rb::molla(mtm));
    schede.addArrangedSubview(&comandi);

    let (scorrimento, elenco) = rb::scorrevole(mtm, 8.0);

    // In fondo: la cartella, i siti, le impostazioni.
    let impostazioni = Impostazioni::carica();
    let cartella = rb::pulsante(
        mtm,
        &impostazioni.cartella.display().to_string(),
        Some("folder"),
        d,
        sel!(apriCartella:),
    );
    cartella.setBordered(false);
    cartella.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
    let in_basso = rb::pila(mtm, false, 4.0);
    in_basso.addArrangedSubview(&cartella);
    in_basso.addArrangedSubview(&rb::molla(mtm));
    in_basso.addArrangedSubview(&rb::pulsante_icona(mtm, "globe", "Siti supportati", d, sel!(siti:), 0));
    in_basso.addArrangedSubview(&rb::pulsante_icona(mtm, "gearshape", "Impostazioni", d, sel!(impostazioni:), 0));

    let tutto = rb::pila(mtm, true, 10.0);
    tutto.setAlignment(NSLayoutAttribute::Leading);
    tutto.setDistribution(NSStackViewDistribution::Fill);
    for v in [&*in_alto as &NSView, &errore, &schede, &scorrimento, &in_basso] {
        tutto.addArrangedSubview(v);
        rb::stessa_larghezza(v, &tutto);
    }
    for v in [&*in_alto as &NSView, &schede, &in_basso] {
        v.setContentHuggingPriority_forOrientation(750.0, NSLayoutConstraintOrientation::Vertical);
    }
    let fondo = NSView::new(mtm);
    rb::aggancia(&tutto, &fondo, NSEdgeInsets { top: 14.0, left: 16.0, bottom: 10.0, right: 16.0 });
    finestra.setContentView(Some(&fondo));
    if impostazioni.in_primo_piano {
        finestra.setLevel(3);
    }
    finestra.makeKeyAndOrderFront(None);
    finestra.makeFirstResponder(Some(&indirizzo));

    UI.set(Some(Ui {
        finestra,
        destinatario: p.retain(),
        indirizzo,
        errore,
        viste,
        comandi,
        firma_comandi: Vec::new(),
        scorrimento,
        elenco,
        cartella,
        schede: Vec::new(),
        firma: vec![(u64::MAX, 0, false, false)],
        colonne: 0,
        coda: Coda::default(),
        scarichi: Vec::new(),
        ferma: false,
        completati: false,
        libreria: None,
        finiti: 0,
        impostazioni,
        appunti: Appunti::nuovi(),
        foglio_impostazioni: None,
        foglio_siti: None,
    }));
    con_ui(Ui::aggiorna);
    rb::ogni(0.25, p, sel!(giro:));
}

pub fn avvia() {
    let mtm = rb::principale();
    let p = Pescatore::new(mtm);
    rb::avvia(mtm, ProtocolObject::from_ref(&*p), |app| {
        Barra::nuova(mtm, "Pescatore", rb::lingua_del_mac("PESCATORE_LINGUA"), Some(sel!(impostazioni:)))
            .archivio(vec![
                Voce::new("Pesca", sel!(pesca:), ""),
                Voce::new("Apri la cartella di salvataggio", sel!(apriCartella:), "o")
                    .con(objc2_app_kit::NSEventModifierFlags::Shift),
            ])
            .composizione()
            .vista(vec![
                Voce::new("Coda", sel!(mostraCoda:), "1"),
                Voce::new("Completati", sel!(mostraCompletati:), "2"),
                Voce::separatore(),
                Voce::new("Siti supportati", sel!(siti:), ""),
            ])
            .finestra()
            .installa(app);
    });
}
