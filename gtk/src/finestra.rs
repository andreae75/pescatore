//! La finestra: indirizzo in alto, coda degli scarichi al centro, cartella e impostazioni in fondo.
//! Come quella per Windows, ma con GTK4. Un timer legge ogni quarto di secondo la fotografia
//! della coda e aggiorna le schede sul posto (senza ricostruirle: i pulsanti restano cliccabili).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use pescatore_nucleo::sito::{siti, trova};
use pescatore_nucleo::{Formato, Impostazioni, formatta_byte, formatta_durata, formatta_velocita};

use crate::coda::{Coda, Scarico, Stato};
use crate::libreria::{self, Fumetto};

const APP_ID: &str = "io.github.andreae75.Pescatore";

const STILE: &str = "
.pesc-scheda { background: alpha(currentColor, 0.06); border-radius: 8px; padding: 10px; }
.pesc-sotto { opacity: 0.75; font-size: 12px; }
.pesc-male { color: #c0392b; font-size: 12px; }
.pesc-errore { background: #7a1f1f; color: white; border-radius: 6px; padding: 8px 12px; }
.pesc-copertina { border-radius: 4px; background: alpha(currentColor, 0.12); }
.pesc-titolo { font-weight: 600; font-size: 20px; }
";

/// Una scheda della coda: i pezzi che cambiano mentre si scarica.
struct Scheda {
    radice: gtk::Box,
    copertina: gtk::Box,
    ha_copertina: bool,
    titolo: gtk::Label,
    dettaglio: gtk::Label,
    cifre: gtk::Label,
    barra: gtk::ProgressBar,
    azioni: gtk::Box,
    /// Da cosa dipendono i pulsanti: quando cambia, si rifanno.
    chiave: String,
}

struct Pescatore {
    finestra: gtk::ApplicationWindow,
    coda: Coda,
    impostazioni: RefCell<Impostazioni>,
    indirizzo: gtk::Entry,
    errore: gtk::Revealer,
    testo_errore: gtk::Label,
    schermate: gtk::Stack,
    elenco: gtk::Box,
    griglia: gtk::FlowBox,
    griglia_vuota: gtk::Stack,
    scheda_coda: gtk::ToggleButton,
    scheda_completati: gtk::ToggleButton,
    comandi: gtk::Box,
    cartella_testo: gtk::Label,
    schede: RefCell<HashMap<u64, Scheda>>,
    ordine: RefCell<Vec<u64>>,
    chiave_comandi: RefCell<String>,
    scarichi: RefCell<Vec<Scarico>>,
    libreria: RefCell<Vec<Fumetto>>,
    finiti: Cell<usize>,
    completati: Cell<bool>,
    /// Il giro della libreria: una lettura vecchia che arriva tardi si butta.
    giro: Cell<u32>,
    puo_chiudere: Cell<bool>,
    /// Gli ultimi indirizzi messi in alto dagli appunti.
    ultimi_appunti: RefCell<String>,
}

type P = Rc<Pescatore>;

fn pulsante(icona: &str, descrizione: &str) -> gtk::Button {
    let b = gtk::Button::from_icon_name(icona);
    b.set_tooltip_text(Some(descrizione));
    b.add_css_class("flat");
    b.set_valign(gtk::Align::Center);
    b
}

fn con_icona(icona: &str, testo: &str) -> gtk::Button {
    let riga = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    riga.append(&gtk::Image::from_icon_name(icona));
    riga.append(&gtk::Label::new(Some(testo)));
    let b = gtk::Button::new();
    b.set_child(Some(&riga));
    b.add_css_class("flat");
    b
}

/// Una copertina rimpicciolita per stare nel riquadro: l'immagine intera, senza tagli.
/// (Un `Picture` si allarga alla misura dell'immagine: va rimpicciolita prima.)
fn immagine(byte: &[u8], larga: i32, alta: i32) -> Option<gtk::Picture> {
    let flusso = gio::MemoryInputStream::from_bytes(&glib::Bytes::from(byte));
    let pixbuf = gtk::gdk_pixbuf::Pixbuf::from_stream_at_scale(
        &flusso,
        larga,
        alta,
        true,
        gio::Cancellable::NONE,
    )
    .ok()?;
    let figura = gtk::Picture::for_paintable(&gdk::Texture::for_pixbuf(&pixbuf));
    figura.set_content_fit(gtk::ContentFit::Contain);
    figura.set_can_shrink(false);
    Some(figura)
}

fn riquadro(larga: i32, alta: i32) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 0);
    b.set_size_request(larga, alta);
    b.set_overflow(gtk::Overflow::Hidden);
    b.add_css_class("pesc-copertina");
    b.set_valign(gtk::Align::Center);
    b.set_halign(gtk::Align::Center);
    b
}

fn segnaposto(icona: &str) -> gtk::Image {
    let i = gtk::Image::from_icon_name(icona);
    i.set_hexpand(true);
    i.set_vexpand(true);
    i
}

/// Quando non c'è niente da mostrare: un invito, non un elenco vuoto.
fn vuoto(titolo: &str, spiegazione: &str) -> gtk::Box {
    let t = gtk::Label::new(Some(titolo));
    t.add_css_class("pesc-titolo");
    let s = gtk::Label::new(Some(spiegazione));
    s.set_wrap(true);
    s.set_max_width_chars(44);
    s.set_justify(gtk::Justification::Center);
    s.set_opacity(0.7);
    let b = gtk::Box::new(gtk::Orientation::Vertical, 6);
    b.set_halign(gtk::Align::Center);
    b.set_valign(gtk::Align::Center);
    b.append(&t);
    b.append(&s);
    b
}

/// Apre il fumetto in Retino, se c'è; altrimenti con il programma predefinito del sistema.
fn leggi(percorso: &Path) {
    let retino = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .map(|c| c.join("retino"))
        .find(|r| r.is_file());
    match retino {
        Some(r) => {
            let _ = std::process::Command::new(r).arg(percorso).spawn();
        }
        None => apri(percorso, None),
    }
}

/// Apre il file o la cartella con il programma predefinito.
fn apri(percorso: &Path, finestra: Option<&gtk::ApplicationWindow>) {
    gtk::FileLauncher::new(Some(&gio::File::for_path(percorso))).launch(
        finestra,
        gio::Cancellable::NONE,
        |_| {},
    );
}

/// Mostra il file nella cartella che lo contiene (o apre la cartella).
fn mostra(percorso: &Path, finestra: &gtk::ApplicationWindow) {
    if percorso.is_dir() {
        apri(percorso, Some(finestra));
    } else {
        gtk::FileLauncher::new(Some(&gio::File::for_path(percorso))).open_containing_folder(
            Some(finestra),
            gio::Cancellable::NONE,
            |_| {},
        );
    }
}

fn indirizzi_supportati(testo: &str) -> Option<String> {
    let indirizzi: Vec<&str> = testo
        .split_whitespace()
        .filter(|p| p.starts_with("https://") || p.starts_with("http://"))
        .filter(|p| trova(p).is_some())
        .collect();
    (!indirizzi.is_empty()).then(|| indirizzi.join(" "))
}

impl Pescatore {
    fn aggiungi(self: &P) {
        let testo = self.indirizzo.text().to_string();
        let mut ok = false;
        let mut errori = Vec::new();
        // Più indirizzi insieme: separati da spazi o a capo.
        for pezzo in testo.split_whitespace() {
            match self.coda.aggiungi(pezzo, &self.impostazioni.borrow()) {
                Ok(()) => ok = true,
                Err(e) => errori.push(e),
            }
        }
        if ok {
            self.indirizzo.set_text("");
        }
        if errori.is_empty() {
            self.errore.set_reveal_child(false);
        } else {
            self.testo_errore
                .set_label(&format!("Indirizzo non riconosciuto\n{}", errori.join("\n")));
            self.errore.set_reveal_child(true);
        }
        self.tick();
    }

    /// Rilegge in sottofondo i fumetti nella cartella di salvataggio.
    fn carica_libreria(self: &P) {
        self.giro.set(self.giro.get() + 1);
        let giro = self.giro.get();
        let cartella = self.impostazioni.borrow().cartella.clone();
        let (invia, ricevi) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = invia.send(libreria::leggi(&cartella));
        });
        let s = self.clone();
        glib::timeout_add_local(Duration::from_millis(100), move || match ricevi.try_recv() {
            Ok(l) => {
                if s.giro.get() == giro {
                    s.mostra_libreria(l);
                }
                glib::ControlFlow::Break
            }
            Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
        });
    }

    fn mostra_libreria(self: &P, l: Vec<Fumetto>) {
        while let Some(f) = self.griglia.first_child() {
            self.griglia.remove(&f);
        }
        self.griglia_vuota
            .set_visible_child_name(if l.is_empty() { "vuoto" } else { "griglia" });
        for f in &l {
            let copertina = riquadro(124, 172);
            match f.copertina.as_deref().and_then(|b| immagine(b, 124, 172)) {
                Some(i) => copertina.append(&i),
                None => copertina.append(&segnaposto("image-x-generic-symbolic")),
            }
            let titolo = gtk::Label::new(Some(&f.titolo));
            titolo.set_wrap(true);
            titolo.set_lines(2);
            titolo.set_ellipsize(gtk::pango::EllipsizeMode::End);
            titolo.set_max_width_chars(16);
            titolo.set_width_chars(16);
            titolo.add_css_class("pesc-sotto");
            let colonna = gtk::Box::new(gtk::Orientation::Vertical, 6);
            colonna.set_halign(gtk::Align::Center);
            colonna.append(&copertina);
            colonna.append(&titolo);
            let b = gtk::Button::new();
            b.set_child(Some(&colonna));
            b.add_css_class("flat");
            b.set_tooltip_text(Some(&f.percorso.display().to_string()));
            let percorso = f.percorso.clone();
            b.connect_clicked(move |_| leggi(&percorso));
            self.griglia.append(&b);
        }
        *self.libreria.borrow_mut() = l;
    }

    fn nuova_scheda(self: &P) -> Scheda {
        let titolo = gtk::Label::new(None);
        titolo.set_xalign(0.0);
        titolo.set_ellipsize(gtk::pango::EllipsizeMode::End);
        titolo.add_css_class("heading");
        let dettaglio = gtk::Label::new(None);
        dettaglio.set_xalign(0.0);
        dettaglio.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let cifre = gtk::Label::new(None);
        cifre.set_xalign(0.0);
        cifre.set_ellipsize(gtk::pango::EllipsizeMode::End);
        cifre.add_css_class("pesc-sotto");
        let barra = gtk::ProgressBar::new();
        barra.set_margin_top(6);
        let centro = gtk::Box::new(gtk::Orientation::Vertical, 2);
        centro.set_hexpand(true);
        centro.set_valign(gtk::Align::Center);
        for w in [
            titolo.upcast_ref::<gtk::Widget>(),
            dettaglio.upcast_ref(),
            cifre.upcast_ref(),
            barra.upcast_ref(),
        ] {
            centro.append(w);
        }
        let copertina = riquadro(48, 64);
        let azioni = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        azioni.set_valign(gtk::Align::Center);
        let radice = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        radice.add_css_class("pesc-scheda");
        radice.append(&copertina);
        radice.append(&centro);
        radice.append(&azioni);
        Scheda {
            radice,
            copertina,
            ha_copertina: false,
            titolo,
            dettaglio,
            cifre,
            barra,
            azioni,
            chiave: String::new(),
        }
    }

    /// I pulsanti di una scheda, secondo lo stato dello scarico.
    fn pulsanti(self: &P, scheda: &Scheda, s: &Scarico) {
        while let Some(f) = scheda.azioni.first_child() {
            scheda.azioni.remove(&f);
        }
        let id = s.id;
        let aggiungi = |icona: &str, testo: &str, fa: Box<dyn Fn(&P)>| {
            let b = pulsante(icona, testo);
            let p = self.clone();
            b.connect_clicked(move |_| {
                fa(&p);
                p.tick();
            });
            scheda.azioni.append(&b);
        };
        let togli = || -> Box<dyn Fn(&P)> { Box::new(move |p| p.coda.rimuovi(id)) };
        // Il log dettagliato di questo scarico, appena c'è.
        if s.log.is_some() && !matches!(s.stato, Stato::InAttesa | Stato::InCorso) {
            let log = s.log.clone().unwrap_or_default();
            aggiungi(
                "text-x-generic-symbolic",
                "Apri il log",
                Box::new(move |p| apri(&log, Some(&p.finestra))),
            );
        }
        match &s.stato {
            Stato::InCorso => {
                aggiungi("media-playback-pause-symbolic", "Pausa", Box::new(move |p| p.coda.pausa(id)));
                aggiungi("process-stop-symbolic", "Annulla", Box::new(move |p| p.coda.annulla(id)));
            }
            Stato::InAttesa | Stato::InPausa => {
                aggiungi("go-up-symbolic", "Sposta su", Box::new(move |p| p.coda.sposta(id, true)));
                aggiungi("go-down-symbolic", "Sposta giù", Box::new(move |p| p.coda.sposta(id, false)));
                if s.stato == Stato::InPausa {
                    aggiungi("media-playback-start-symbolic", "Riprendi", Box::new(move |p| p.coda.riprendi(id)));
                } else {
                    aggiungi("media-playback-pause-symbolic", "Pausa", Box::new(move |p| p.coda.pausa(id)));
                }
                aggiungi("process-stop-symbolic", "Annulla", Box::new(move |p| p.coda.annulla(id)));
            }
            Stato::Finito(percorso) => {
                let (a, b) = (percorso.clone(), percorso.clone());
                aggiungi("document-open-symbolic", "Leggi", Box::new(move |_| leggi(&a)));
                aggiungi("folder-symbolic", "Mostra nella cartella", Box::new(move |p| mostra(&b, &p.finestra)));
                aggiungi("edit-clear-symbolic", "Togli dall'elenco", togli());
            }
            _ => {
                aggiungi("view-refresh-symbolic", "Riprova", Box::new(move |p| p.coda.riprova(id)));
                aggiungi("edit-clear-symbolic", "Togli dall'elenco", togli());
            }
        }
    }

    fn aggiorna_scheda(self: &P, scheda: &mut Scheda, s: &Scarico) {
        let nome = if s.titolo.is_empty() { &s.url } else { &s.titolo };
        scheda.titolo.set_label(nome);
        let dettaglio = match &s.stato {
            Stato::InAttesa => "in attesa".to_string(),
            Stato::InPausa if s.totale > 0 => format!("in pausa · {} di {} pagine", s.fatte, s.totale),
            Stato::InPausa => "in pausa".to_string(),
            Stato::InCorso if s.totale == 0 => {
                if s.messaggio.is_empty() { "leggo la pagina…".into() } else { s.messaggio.clone() }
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
        scheda.dettaglio.set_label(&format!("{} · {dettaglio}", s.sito));
        scheda.dettaglio.set_css_classes(&[if male { "pesc-male" } else { "pesc-sotto" }]);

        let in_corso = s.stato == Stato::InCorso;
        if in_corso && s.statistiche.totale > 0 {
            let st = &s.statistiche;
            let manca = st.mancanti.map_or("…".to_string(), formatta_durata);
            scheda.cifre.set_label(&format!(
                "{} di {} pagine · {} · {} · mancano {manca}",
                st.fatte(),
                st.totale,
                formatta_byte(st.byte),
                formatta_velocita(st.velocita)
            ));
            scheda.cifre.set_visible(true);
        } else {
            scheda.cifre.set_visible(false);
        }
        scheda.barra.set_visible(in_corso);
        if in_corso {
            if s.totale == 0 {
                scheda.barra.pulse();
            } else {
                scheda.barra.set_fraction(s.fatte as f64 / s.totale as f64);
            }
        }

        if !scheda.ha_copertina {
            let figura = match s.copertina.as_deref().and_then(|b| immagine(b, 48, 64)) {
                Some(i) => {
                    scheda.ha_copertina = true;
                    i.upcast::<gtk::Widget>()
                }
                None => {
                    let icona = match s.stato {
                        Stato::InAttesa => "preferences-system-time-symbolic",
                        Stato::InCorso => "folder-download-symbolic",
                        Stato::InPausa => "media-playback-pause-symbolic",
                        Stato::Finito(_) => "object-select-symbolic",
                        Stato::Annullato => "process-stop-symbolic",
                        _ => "dialog-warning-symbolic",
                    };
                    segnaposto(icona).upcast()
                }
            };
            while let Some(f) = scheda.copertina.first_child() {
                scheda.copertina.remove(&f);
            }
            scheda.copertina.append(&figura);
        }

        let chiave = format!(
            "{}{}",
            match s.stato {
                Stato::InAttesa => 'a',
                Stato::InCorso => 'c',
                Stato::InPausa => 'p',
                Stato::Finito(_) => 'f',
                _ => 'e',
            },
            s.log.is_some()
        );
        if chiave != scheda.chiave {
            scheda.chiave = chiave;
            scheda.ha_copertina = scheda.ha_copertina && s.copertina.is_some();
            self.pulsanti(scheda, s);
        }
    }

    /// I comandi di tutta la coda, solo quando servono.
    fn aggiorna_comandi(self: &P, ferma: bool) {
        let scarichi = self.scarichi.borrow();
        let conta = |f: fn(&Stato) -> bool| scarichi.iter().filter(|s| f(&s.stato)).count();
        let in_attesa = conta(|s| *s == Stato::InAttesa);
        let in_corso = conta(|s| *s == Stato::InCorso);
        let in_pausa = conta(|s| *s == Stato::InPausa);
        let completati = conta(|s| matches!(s, Stato::Finito(_)));
        let attivi = in_attesa + in_corso + in_pausa;
        self.scheda_coda.set_label(&if attivi > 0 { format!("Coda ({attivi})") } else { "Coda".into() });

        let riprendi = ferma || (in_pausa > 0 && in_corso == 0);
        let pausa = !riprendi && in_corso + in_attesa > 0;
        let salta = in_corso > 0 && in_attesa > 0;
        let chiave = format!("{}{riprendi}{pausa}{salta}{completati}", self.completati.get());
        if chiave == *self.chiave_comandi.borrow() {
            return;
        }
        *self.chiave_comandi.borrow_mut() = chiave;
        while let Some(f) = self.comandi.first_child() {
            self.comandi.remove(&f);
        }
        if self.completati.get() {
            return;
        }
        let aggiungi = |icona: &str, testo: &str, fa: Box<dyn Fn(&P)>| {
            let b = con_icona(icona, testo);
            let p = self.clone();
            b.connect_clicked(move |_| {
                fa(&p);
                p.tick();
            });
            self.comandi.append(&b);
        };
        if riprendi {
            aggiungi("media-playback-start-symbolic", "Riprendi tutto", Box::new(|p| p.coda.riprendi_tutto()));
        } else if pausa {
            aggiungi("media-playback-pause-symbolic", "Pausa tutto", Box::new(|p| p.coda.pausa_tutto()));
        }
        if salta {
            aggiungi("go-next-symbolic", "Salta", Box::new(|p| p.coda.salta()));
        }
        if completati > 0 {
            aggiungi(
                "edit-clear-symbolic",
                &format!("Togli completati ({completati})"),
                Box::new(|p| p.coda.togli_completati()),
            );
        }
    }

    /// Ogni quarto di secondo: rilegge lo stato degli scarichi e aggiorna la finestra.
    fn tick(self: &P) {
        let (scarichi, ferma) = self.coda.foto();
        let percento = scarichi
            .iter()
            .find(|s| s.stato == Stato::InCorso && s.totale > 0)
            .map(|s| s.fatte * 100 / s.totale);
        self.finestra.set_title(Some(&match percento {
            Some(p) => format!("Pescatore · {p}%"),
            None => "Pescatore".into(),
        }));

        // Le schede: quelle che non ci sono più si tolgono, le altre si aggiornano sul posto.
        let ids: Vec<u64> = scarichi.iter().map(|s| s.id).collect();
        let mut schede = self.schede.borrow_mut();
        schede.retain(|id, sc| {
            let resta = ids.contains(id);
            if !resta {
                self.elenco.remove(&sc.radice);
            }
            resta
        });
        for s in &scarichi {
            let mut sc = schede.remove(&s.id).unwrap_or_else(|| self.nuova_scheda());
            self.aggiorna_scheda(&mut sc, s);
            schede.insert(s.id, sc);
        }
        if *self.ordine.borrow() != ids {
            while let Some(f) = self.elenco.first_child() {
                self.elenco.remove(&f);
            }
            for id in &ids {
                if let Some(sc) = schede.get(id) {
                    self.elenco.append(&sc.radice);
                }
            }
            *self.ordine.borrow_mut() = ids;
        }
        drop(schede);

        let finiti = scarichi.iter().filter(|s| matches!(s.stato, Stato::Finito(_))).count();
        let vuota = scarichi.is_empty();
        *self.scarichi.borrow_mut() = scarichi;
        self.aggiorna_comandi(ferma);
        if finiti > self.finiti.get() && self.completati.get() {
            self.carica_libreria();
        }
        self.finiti.set(finiti);
        self.schermate.set_visible_child_name(if self.completati.get() {
            "completati"
        } else if vuota {
            "vuota"
        } else {
            "coda"
        });
    }

    fn vista(self: &P, completati: bool) {
        self.completati.set(completati);
        self.scheda_coda.set_active(!completati);
        self.scheda_completati.set_active(completati);
        self.chiave_comandi.borrow_mut().clear();
        if completati {
            self.carica_libreria();
        }
        self.tick();
    }

    fn aggiorna_cartella(&self) {
        let c = self.impostazioni.borrow().cartella.display().to_string();
        self.cartella_testo.set_label(&c);
    }

    fn sfoglia(self: &P, entry: &gtk::Entry, padre: &gtk::Window) {
        let dialogo = gtk::FileDialog::builder().title("Cartella di salvataggio").build();
        let entry = entry.clone();
        dialogo.select_folder(Some(padre), gio::Cancellable::NONE, move |r| {
            if let Some(p) = r.ok().and_then(|f| f.path()) {
                entry.set_text(&p.display().to_string());
            }
        });
    }

    fn impostazioni_dialogo(self: &P) {
        let titolo = |t: &str| {
            let l = gtk::Label::new(Some(t));
            l.set_xalign(0.0);
            l.add_css_class("heading");
            l.set_margin_top(8);
            l
        };
        let nota = |t: &str| {
            let l = gtk::Label::new(Some(t));
            l.set_xalign(0.0);
            l.set_wrap(true);
            l.set_max_width_chars(48);
            l.add_css_class("pesc-sotto");
            l
        };
        let corpo = gtk::Box::new(gtk::Orientation::Vertical, 4);
        corpo.set_margin_top(12);
        corpo.set_margin_bottom(16);
        corpo.set_margin_start(16);
        corpo.set_margin_end(16);
        let finestra = gtk::Window::builder()
            .title("Impostazioni")
            .modal(true)
            .transient_for(&self.finestra)
            .default_width(460)
            .child(&corpo)
            .build();

        let imp = self.impostazioni.borrow().clone();
        // Cartella.
        let cartella = gtk::Entry::new();
        cartella.set_text(&imp.cartella.display().to_string());
        cartella.set_hexpand(true);
        let sfoglia = gtk::Button::with_label("Sfoglia…");
        let riga = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        riga.append(&cartella);
        riga.append(&sfoglia);
        let p = self.clone();
        cartella.connect_changed(move |e| {
            let t = e.text().trim().to_string();
            if !t.is_empty() {
                p.impostazioni.borrow_mut().cartella = PathBuf::from(t);
                p.impostazioni.borrow().salva();
                p.aggiorna_cartella();
            }
        });
        let (p, c, f) = (self.clone(), cartella.clone(), finestra.clone());
        sfoglia.connect_clicked(move |_| p.sfoglia(&c, &f));

        // Formato.
        let formato = gtk::DropDown::from_strings(&["Automatico", "Cartella", "File CBR"]);
        formato.set_selected(match imp.formato {
            None => 0,
            Some(Formato::Cartella) => 1,
            Some(Formato::Cbr) => 2,
        });
        let p = self.clone();
        formato.connect_selected_notify(move |d| {
            p.impostazioni.borrow_mut().formato = match d.selected() {
                1 => Some(Formato::Cartella),
                2 => Some(Formato::Cbr),
                _ => None,
            };
            p.impostazioni.borrow().salva();
        });

        // Cookie: restano nel file delle impostazioni, mai in chiaro nella finestra.
        let cookie = gtk::PasswordEntry::new();
        cookie.set_show_peek_icon(true);
        cookie.set_placeholder_text(Some("ipb_member_id=…; ipb_pass_hash=…; sk=…"));
        if let Some(c) = &imp.cookie_ehentai {
            cookie.set_text(c);
        }
        let p = self.clone();
        cookie.connect_changed(move |e| {
            let t = e.text().trim().to_string();
            p.impostazioni.borrow_mut().cookie_ehentai = Some(t).filter(|c| !c.is_empty());
            p.impostazioni.borrow().salva();
        });

        corpo.append(&titolo("Cartella di salvataggio"));
        corpo.append(&riga);
        corpo.append(&titolo("Formato"));
        corpo.append(&formato);
        corpo.append(&nota("Automatico: 4chan e freexcafe in una cartella, gli altri siti in un file CBR."));
        corpo.append(&titolo("Cookie di e-hentai (facoltativo)"));
        corpo.append(&cookie);
        corpo.append(&nota("Restano solo in questo computer, nel file delle impostazioni."));
        let chiudi = gtk::Button::with_label("Chiudi");
        chiudi.set_halign(gtk::Align::End);
        chiudi.set_margin_top(12);
        let f = finestra.clone();
        chiudi.connect_clicked(move |_| f.close());
        corpo.append(&chiudi);
        finestra.present();
    }

    /// L'elenco dei siti che sappiamo leggere, ognuno con il suo collegamento.
    fn siti_dialogo(self: &P) {
        let corpo = gtk::Box::new(gtk::Orientation::Vertical, 10);
        corpo.set_margin_top(12);
        corpo.set_margin_bottom(12);
        corpo.set_margin_start(16);
        corpo.set_margin_end(16);
        for s in siti() {
            let nome = gtk::Label::new(Some(s.nome()));
            nome.set_xalign(0.0);
            nome.add_css_class("heading");
            let cosa = gtk::Label::new(Some(s.cosa_scarica()));
            cosa.set_xalign(0.0);
            cosa.set_wrap(true);
            let link = gtk::LinkButton::with_label(s.indirizzo(), s.indirizzo());
            link.set_halign(gtk::Align::Start);
            link.set_margin_start(0);
            let esempio = gtk::Label::new(Some(&format!("Esempio: {}", s.esempio())));
            esempio.set_xalign(0.0);
            esempio.set_wrap(true);
            esempio.set_selectable(true);
            esempio.set_max_width_chars(52);
            esempio.add_css_class("pesc-sotto");
            let riga = gtk::Box::new(gtk::Orientation::Vertical, 1);
            for w in [nome.upcast_ref::<gtk::Widget>(), cosa.upcast_ref(), link.upcast_ref(), esempio.upcast_ref()] {
                riga.append(w);
            }
            corpo.append(&riga);
        }
        let scorri = gtk::ScrolledWindow::new();
        scorri.set_child(Some(&corpo));
        scorri.set_propagate_natural_height(true);
        scorri.set_max_content_height(460);
        gtk::Window::builder()
            .title("Siti supportati")
            .modal(true)
            .transient_for(&self.finestra)
            .default_width(520)
            .child(&scorri)
            .build()
            .present();
    }
}

fn costruisci(app: &gtk::Application) -> P {
    if let Some(display) = gdk::Display::default() {
        let stile = gtk::CssProvider::new();
        stile.load_from_string(STILE);
        gtk::style_context_add_provider_for_display(&display, &stile, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }

    // In alto: l'indirizzo e «Pesca».
    let indirizzo = gtk::Entry::new();
    indirizzo.set_placeholder_text(Some("Incolla l'indirizzo di una galleria o di un thread"));
    indirizzo.set_hexpand(true);
    let pesca = gtk::Button::new();
    let riga_pesca = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    riga_pesca.append(&gtk::Image::from_icon_name("folder-download-symbolic"));
    riga_pesca.append(&gtk::Label::new(Some("Pesca")));
    pesca.set_child(Some(&riga_pesca));
    pesca.add_css_class("suggested-action");
    let in_alto = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    in_alto.append(&indirizzo);
    in_alto.append(&pesca);

    let testo_errore = gtk::Label::new(None);
    testo_errore.set_wrap(true);
    testo_errore.set_xalign(0.0);
    testo_errore.set_hexpand(true);
    testo_errore.set_selectable(true);
    let chiudi_errore = gtk::Button::from_icon_name("window-close-symbolic");
    chiudi_errore.add_css_class("flat");
    let riga_errore = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    riga_errore.add_css_class("pesc-errore");
    riga_errore.append(&testo_errore);
    riga_errore.append(&chiudi_errore);
    let errore = gtk::Revealer::new();
    errore.set_child(Some(&riga_errore));

    // Le schede «Coda» e «Completati», e i comandi di tutta la coda.
    let scheda_coda = gtk::ToggleButton::with_label("Coda");
    scheda_coda.set_active(true);
    let scheda_completati = gtk::ToggleButton::with_label("Completati");
    scheda_completati.set_group(Some(&scheda_coda));
    let schede_box = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    schede_box.add_css_class("linked");
    schede_box.append(&scheda_coda);
    schede_box.append(&scheda_completati);
    let comandi = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    comandi.set_halign(gtk::Align::End);
    comandi.set_hexpand(true);
    let barra_schede = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    barra_schede.append(&schede_box);
    barra_schede.append(&comandi);

    // Il centro: la coda, la griglia dei completati, o un invito.
    let elenco = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let griglia = gtk::FlowBox::new();
    griglia.set_selection_mode(gtk::SelectionMode::None);
    griglia.set_homogeneous(true);
    griglia.set_valign(gtk::Align::Start);
    griglia.set_halign(gtk::Align::Start);
    griglia.set_max_children_per_line(30);
    let griglia_vuota = gtk::Stack::new();
    griglia_vuota.add_named(&griglia, Some("griglia"));
    griglia_vuota.add_named(
        &vuoto("Ancora nessun fumetto", "Quelli scaricati nella cartella di salvataggio compaiono qui."),
        Some("vuoto"),
    );
    let schermate = gtk::Stack::new();
    let scorri = |w: &gtk::Widget| {
        let s = gtk::ScrolledWindow::new();
        s.set_child(Some(w));
        s.set_vexpand(true);
        s
    };
    schermate.add_named(&scorri(elenco.upcast_ref()), Some("coda"));
    schermate.add_named(&scorri(griglia_vuota.upcast_ref()), Some("completati"));
    schermate.add_named(
        &vuoto("Nessuno scarico", "Incolla l'indirizzo di una galleria: finisce in coda e Pescatore la scarica."),
        Some("vuota"),
    );
    schermate.set_vexpand(true);

    // In fondo: la cartella, i siti e le impostazioni.
    let cartella_testo = gtk::Label::new(None);
    cartella_testo.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    let riga_cartella = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    riga_cartella.append(&gtk::Image::from_icon_name("folder-symbolic"));
    riga_cartella.append(&cartella_testo);
    let cartella = gtk::Button::new();
    cartella.set_child(Some(&riga_cartella));
    cartella.add_css_class("flat");
    cartella.set_hexpand(true);
    cartella.set_halign(gtk::Align::Start);
    cartella.set_tooltip_text(Some("Apri la cartella di salvataggio"));
    let siti_btn = pulsante("network-workgroup-symbolic", "Siti supportati");
    let imp_btn = pulsante("preferences-system-symbolic", "Impostazioni");
    let in_basso = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    in_basso.append(&cartella);
    in_basso.append(&siti_btn);
    in_basso.append(&imp_btn);

    let tutto = gtk::Box::new(gtk::Orientation::Vertical, 10);
    tutto.set_margin_top(14);
    tutto.set_margin_bottom(10);
    tutto.set_margin_start(16);
    tutto.set_margin_end(16);
    for w in [
        in_alto.upcast_ref::<gtk::Widget>(),
        errore.upcast_ref(),
        barra_schede.upcast_ref(),
        schermate.upcast_ref(),
        in_basso.upcast_ref(),
    ] {
        tutto.append(w);
    }
    let finestra = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Pescatore")
        .default_width(660)
        .default_height(640)
        .child(&tutto)
        .build();

    let p = Rc::new(Pescatore {
        finestra: finestra.clone(),
        coda: Coda::default(),
        impostazioni: RefCell::new(Impostazioni::carica()),
        indirizzo: indirizzo.clone(),
        errore: errore.clone(),
        testo_errore,
        schermate,
        elenco,
        griglia,
        griglia_vuota,
        scheda_coda: scheda_coda.clone(),
        scheda_completati: scheda_completati.clone(),
        comandi,
        cartella_testo,
        schede: RefCell::new(HashMap::new()),
        ordine: RefCell::new(Vec::new()),
        chiave_comandi: RefCell::new(String::new()),
        scarichi: RefCell::new(Vec::new()),
        libreria: RefCell::new(Vec::new()),
        finiti: Cell::new(0),
        completati: Cell::new(false),
        giro: Cell::new(0),
        puo_chiudere: Cell::new(false),
        ultimi_appunti: RefCell::new(String::new()),
    });
    p.aggiorna_cartella();
    p.schermate.set_visible_child_name("vuota");

    // Collegamenti.
    chiudi_errore.connect_clicked(move |_| errore.set_reveal_child(false));
    let s = p.clone();
    pesca.connect_clicked(move |_| s.aggiungi());
    let s = p.clone();
    indirizzo.connect_activate(move |_| s.aggiungi());
    let s = p.clone();
    scheda_coda.connect_clicked(move |_| s.vista(false));
    let s = p.clone();
    scheda_completati.connect_clicked(move |_| s.vista(true));
    let s = p.clone();
    cartella.connect_clicked(move |_| {
        let c = s.impostazioni.borrow().cartella.clone();
        let _ = std::fs::create_dir_all(&c);
        apri(&c, Some(&s.finestra));
    });
    let s = p.clone();
    siti_btn.connect_clicked(move |_| s.siti_dialogo());
    let s = p.clone();
    imp_btn.connect_clicked(move |_| s.impostazioni_dialogo());

    // Gli appunti: quando si copia l'indirizzo di un sito supportato, finisce nella barra.
    // Il testo copiato si guarda solo qui, non si salva e non va nei log.
    let appunti = finestra.clipboard();
    let s = Rc::downgrade(&p);
    let primo = Rc::new(Cell::new(true));
    appunti.connect_changed(move |a| {
        // Quello che c'è negli appunti all'avvio non conta.
        if primo.replace(false) {
            return;
        }
        let s = s.clone();
        a.read_text_async(gio::Cancellable::NONE, move |r| {
            let (Some(s), Ok(Some(testo))) = (s.upgrade(), r) else { return };
            if let Some(indirizzi) = indirizzi_supportati(&testo) {
                if *s.ultimi_appunti.borrow() != indirizzi {
                    *s.ultimi_appunti.borrow_mut() = indirizzi.clone();
                    s.indirizzo.set_text(&indirizzi);
                    s.errore.set_reveal_child(false);
                }
            }
        });
    });

    // Chiudere con scarichi in corso li perderebbe: si chiede.
    let s = p.clone();
    finestra.connect_close_request(move |f| {
        let attivi = s
            .scarichi
            .borrow()
            .iter()
            .any(|d| matches!(d.stato, Stato::InCorso | Stato::InAttesa));
        if !attivi || s.puo_chiudere.get() {
            return glib::Propagation::Proceed;
        }
        let avviso = gtk::AlertDialog::builder()
            .message("Ci sono scarichi in corso")
            .detail("Chiudendo Pescatore si fermano. Quello che hai già scaricato resta e, riprovando, si riprende da lì.")
            .buttons(["Resta", "Chiudi"])
            .cancel_button(0)
            .default_button(0)
            .build();
        let (s, f) = (s.clone(), f.clone());
        avviso.choose(Some(&f.clone()), gio::Cancellable::NONE, move |r| {
            if r == Ok(1) {
                s.puo_chiudere.set(true);
                f.close();
            }
        });
        glib::Propagation::Stop
    });

    let s = Rc::downgrade(&p);
    glib::timeout_add_local(Duration::from_millis(250), move || match s.upgrade() {
        Some(s) => {
            s.tick();
            glib::ControlFlow::Continue
        }
        None => glib::ControlFlow::Break,
    });
    p
}

pub fn avvia() -> glib::ExitCode {
    let app = gtk::Application::builder().application_id(APP_ID).build();
    let finestra: Rc<RefCell<Option<P>>> = Rc::new(RefCell::new(None));
    app.connect_activate(move |app| {
        let p = finestra.borrow_mut().get_or_insert_with(|| costruisci(app)).clone();
        p.finestra.present();
    });
    app.run()
}
