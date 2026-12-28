//! La finestra: indirizzo in alto, coda degli scarichi al centro, cartella e impostazioni in fondo.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use pescatore_nucleo::sito::siti;
use pescatore_nucleo::{Formato, Impostazioni, formatta_byte, formatta_durata, formatta_velocita};
use windows_reactor::*;

use crate::appunti::Appunti;
use crate::avviso::{self, Avviso};
use crate::coda::{Coda, Pezzo, Scarico, Stato};
use crate::libreria::{self, Fumetto};
use crate::vassoio::{self, Richiesta, Vassoio};
use crate::{icona, primopiano};

const FORMATI: [&str; 3] = ["Automatico", "Cartella", "File CBR"];

#[derive(Clone)]
enum Messaggio {
    Tick,
    Indirizzo(String),
    Aggiungi,
    Annulla(u64),
    Pausa(u64),
    Riprendi(u64),
    PausaTutto,
    RiprendiTutto,
    Salta,
    Sposta(u64, bool),
    Vista(Option<String>),
    Libreria(Vec<Fumetto>),
    ApriFumetto(usize),
    Cerca(String),
    /// Un riquadro dei completati aperto o chiuso.
    Gruppo(String, bool),
    Leggi(u64),
    ChiudiErrore,
    Riprova(u64),
    Rimuovi(u64),
    TogliCompletati,
    Apri(u64),
    ApriLog(u64),
    ApriCartella,
    ApriImpostazioni,
    ApriSiti,
    ChiudiSiti,
    ApriIndirizzo(String),
    ChiudiImpostazioni,
    Cartella(String),
    Sfoglia,
    Scelta(Option<PathBuf>),
    Formato(Option<usize>),
    Cookie(String),
    PrimoPiano(bool),
}

struct Pescatore {
    coda: Coda,
    scarichi: Vec<Scarico>,
    /// «Pausa tutto» attivo.
    ferma: bool,
    /// Si vede la griglia dei completati invece della coda.
    completati: bool,
    /// `None` finché la prima lettura non è finita.
    libreria: Option<Vec<Fumetto>>,
    /// Quello che si cerca tra i completati.
    cerca: String,
    /// I siti richiusi nei completati.
    chiusi: std::collections::HashSet<String>,
    /// Quanti scarichi finiti c'erano: quando cambia, si rilegge la libreria.
    finiti: usize,
    impostazioni: Impostazioni,
    indirizzo: String,
    errore: Option<String>,
    impostazioni_aperte: bool,
    siti_aperti: bool,
    finestra_pronta: bool,
    appunti: Appunti,
    /// L'icona nella barra di sistema, creata con la finestra.
    vassoio: Option<Vassoio>,
}

/// Apre Esplora file sulla cartella, o sul file `.cbr` selezionato.
/// Apre il fumetto in Retino, che sta nella stessa cartella di Pescatore (`C:\Bin\Rustbox`);
/// senza Retino lo mostra in Esplora file. Un video va al lettore di Windows.
fn leggi(percorso: &Path) {
    if libreria::e_video(percorso) {
        // Esplora, con un file, lo apre con il suo programma.
        let _ = std::process::Command::new("explorer").arg(percorso).spawn();
        return;
    }
    let retino = std::env::current_exe()
        .ok()
        .and_then(|e| Some(e.parent()?.join("Retino.exe")))
        .filter(|r| r.is_file());
    match retino {
        Some(r) => {
            let _ = std::process::Command::new(r).arg(percorso).spawn();
        }
        None => mostra_in_esplora(percorso),
    }
}

fn mostra_in_esplora(percorso: &Path) {
    use std::os::windows::process::CommandExt;
    let mut comando = std::process::Command::new("explorer");
    if percorso.is_dir() {
        comando.arg(percorso);
    } else {
        // Con gli spazi nel nome Esplora vuole le virgolette solo attorno al percorso
        // (`/select,"C:\a b\c.cbr"`), non attorno a tutto l'argomento, che è quello
        // che farebbe `arg`: in quel caso apre la cartella di casa.
        comando.raw_arg(format!("/select,\"{}\"", percorso.display()));
    }
    let _ = comando.spawn();
}

/// La mappa dello scarico, come quelle dei vecchi deframmentatori: 100 quadratini, uno per
/// ogni centesimo, su due righe.
const COLONNE: usize = 50;
const QUADRATINI: usize = 100;
/// Quello che nella finestra sta ai lati della mappa: margini, riquadro del sito e pulsanti.
const AI_LATI: f64 = 250.0;

/// Ogni quadratino riassume i pezzi del suo centesimo (con meno di cento pezzi, un pezzo ne
/// prende più d'uno): un fallito si vede sempre, ed è pieno solo quando lo è tutto il gruppo
/// (viola mentre si riempie).
fn mappa(pezzi: &[Pezzo], in_corso: bool) -> View {
    // I quadratini si allargano con la finestra.
    let larga = primopiano::larghezza().unwrap_or(660.0) - AI_LATI;
    let lato = ((larga / COLONNE as f64).floor() - 2.0).clamp(6.0, 16.0);
    let quanti = if pezzi.is_empty() { 0 } else { QUADRATINI };
    // Il primo pezzo ancora da fare è quello che si sta scaricando.
    let ora = pezzi.iter().position(|p| *p == Pezzo::DaFare);
    let mut quadratini = Vec::with_capacity(quanti);
    for n in 0..quanti {
        let da = n * pezzi.len() / quanti;
        let a = ((n + 1) * pezzi.len() / quanti).max(da + 1);
        let gruppo = &pezzi[da..a];
        let (r, g, b) = if gruppo.contains(&Pezzo::Fallito) {
            (255, 200, 40)
        } else if in_corso && ora.is_some_and(|i| (da..a).contains(&i)) {
            (170, 140, 255)
        } else if gruppo.contains(&Pezzo::DaFare) {
            (110, 110, 110)
        } else if gruppo.iter().all(|p| *p == Pezzo::GiaPresente) {
            (70, 225, 100)
        } else {
            (255, 80, 85)
        };
        quadratini.push(
            Border::new()
                .width(lato)
                .height(lato)
                .margin(Thickness::new(0.0, 0.0, 2.0, 2.0))
                .background(Color::argb(255, r, g, b)),
        );
    }
    let mut righe = Vec::new();
    let mut resto = quadratini.into_iter().peekable();
    while resto.peek().is_some() {
        let riga: Vec<(u64, View)> = resto
            .by_ref()
            .take(COLONNE)
            .enumerate()
            .map(|(i, q)| (i as u64, q.into()))
            .collect();
        righe.push((
            righe.len() as u64,
            View::from(
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .keyed_children(riga),
            ),
        ));
    }
    StackPanel::new()
        .margin(Thickness::new(0.0, 6.0, 0.0, 0.0))
        .keyed_children(righe)
}

/// Una copertina: riempie il riquadro, tagliando i bordi se le proporzioni non tornano.
fn immagine(byte: &Arc<[u8]>) -> View {
    Image::new()
        .source_data(EncodedImage::new(byte.clone()))
        .stretch(Stretch::UniformToFill)
        .into()
}

/// Quando non c'è niente da mostrare: un invito, non un elenco vuoto.
fn vuoto(titolo: &str, spiegazione: &str) -> View {
    StackPanel::new()
        .spacing(6.0)
        .horizontal_alignment(HorizontalAlignment::Center)
        .margin(Thickness::new(0.0, 48.0, 0.0, 0.0))
        .children((
            TextBlock::new()
                .text(titolo)
                .font_size(20.0)
                .font_weight(FontWeight::SEMI_BOLD)
                .horizontal_alignment(HorizontalAlignment::Center),
            TextBlock::new()
                .text(spiegazione)
                .opacity(0.7)
                .text_wrapping(TextWrapping::Wrap)
                .max_width(380.0)
                .horizontal_alignment(HorizontalAlignment::Center),
        ))
        .into()
}

impl Pescatore {
    fn pulsante(icona: Symbol, descrizione: &str, al_clic: Callback<()>) -> View {
        Self::pulsante_con(SymbolIcon::new().symbol(icona), descrizione, al_clic)
    }

    fn pulsante_con(icona: impl Into<View>, descrizione: &str, al_clic: Callback<()>) -> View {
        Button::new()
            .style(ButtonStyle::Subtle)
            .on_click(al_clic)
            .automation_name(descrizione)
            .content(icona)
            .tooltip(descrizione)
    }

    /// Icona e scritta, per i comandi di tutta la coda.
    fn comando(icona: Symbol, testo: &str, al_clic: Callback<()>) -> View {
        Button::new()
            .style(ButtonStyle::Subtle)
            .on_click(al_clic)
            .automation_name(testo)
            .content(
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(6.0)
                    .children((
                        SymbolIcon::new().symbol(icona),
                        TextBlock::new().text(testo),
                    )),
            )
    }

    fn aggiungi(&mut self) {
        let mut ok = false;
        let mut errori = Vec::new();
        // Più indirizzi insieme: separati da spazi o a capo.
        for pezzo in self.indirizzo.split_whitespace() {
            match self.coda.aggiungi(pezzo, &self.impostazioni) {
                Ok(()) => ok = true,
                Err(e) => errori.push(e),
            }
        }
        if ok {
            self.indirizzo.clear();
        }
        self.errore = (!errori.is_empty()).then(|| errori.join("\n"));
    }

    /// Rilegge in sottofondo i fumetti nella cartella di salvataggio.
    fn carica_libreria(&self, contesto: &ComponentContext<Self>) {
        let cartella = self.impostazioni.cartella.clone();
        contesto.spawn_background(move |_| Messaggio::Libreria(libreria::leggi(&cartella)));
    }

    fn scheda(&self, s: &Scarico, vista: &mut ViewContext<Self>) -> View {
        let id = s.id;
        let (icona, colore) = match &s.stato {
            Stato::InAttesa => (Symbol::Clock, Color::argb(40, 128, 128, 128)),
            Stato::InCorso => (Symbol::Download, Color::argb(60, 0, 120, 212)),
            Stato::InPausa => (Symbol::Pause, Color::argb(60, 202, 140, 0)),
            Stato::Finito(_) => (Symbol::Accept, Color::argb(60, 16, 124, 16)),
            Stato::ConErrori(..) | Stato::Fallito(_) => {
                (Symbol::Important, Color::argb(60, 196, 43, 28))
            }
            Stato::Annullato => (Symbol::Cancel, Color::argb(40, 128, 128, 128)),
        };
        let nome = if s.titolo.is_empty() {
            &s.url
        } else {
            &s.titolo
        };
        let dettaglio = match &s.stato {
            Stato::InAttesa => "in attesa".to_string(),
            Stato::InPausa if s.totale > 0 => {
                format!("in pausa · {} di {} pagine", s.fatte, s.totale)
            }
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
            Stato::ConErrori(_, n) => {
                format!("{n} immagini mancanti: la cartella resta, puoi riprovare")
            }
            Stato::Annullato => "annullato".into(),
            Stato::Fallito(e) => e.clone(),
        };
        let male = matches!(s.stato, Stato::ConErrori(..) | Stato::Fallito(_));
        let riga = |testo: String| {
            TextBlock::new()
                .text(testo)
                .font_size(12.0)
                .text_trimming(TextTrimming::CharacterEllipsis)
                .max_lines(1)
        };

        let mut centro: Vec<View> = vec![
            TextBlock::new()
                .text(nome.clone())
                .font_size(15.0)
                .font_weight(FontWeight::SEMI_BOLD)
                .text_trimming(TextTrimming::CharacterEllipsis)
                .max_lines(1)
                .into(),
            if male {
                riga(format!("{} · {dettaglio}", s.sito))
                    .foreground(ThemeBrush::SystemCritical)
                    .into()
            } else {
                riga(format!("{} · {dettaglio}", s.sito))
                    .opacity(0.75)
                    .into()
            },
        ];
        if s.stato == Stato::InCorso && s.statistiche.totale > 0 {
            let st = &s.statistiche;
            let manca = st.mancanti.map_or("…".to_string(), formatta_durata);
            centro.push(
                riga(format!(
                    "{}% · {} di {} pagine · {} · {} · mancano {manca}",
                    st.fatte() * 100 / st.totale,
                    st.fatte(),
                    st.totale,
                    formatta_byte(st.byte),
                    formatta_velocita(st.velocita)
                ))
                .opacity(0.75)
                .into(),
            );
        }
        let in_corso = s.stato == Stato::InCorso;
        let fermo_a_meta = matches!(s.stato, Stato::InPausa | Stato::ConErrori(..));
        if (in_corso || fermo_a_meta) && !s.pezzi.is_empty() {
            centro.push(mappa(&s.pezzi, in_corso));
        } else if in_corso {
            // Finché non si sa quanti sono i pezzi.
            centro.push(
                ProgressBar::new()
                    .is_indeterminate(true)
                    .margin(Thickness::new(0.0, 6.0, 0.0, 0.0))
                    .into(),
            );
        }

        let cb = |m: Messaggio| vista.message(m);
        let togli = || {
            Self::pulsante(
                Symbol::Clear,
                "Togli dall'elenco",
                cb(Messaggio::Rimuovi(id)),
            )
        };
        let mut azioni: Vec<View> = match &s.stato {
            Stato::InCorso => vec![
                Self::pulsante(Symbol::Pause, "Pausa", cb(Messaggio::Pausa(id))),
                Self::pulsante(Symbol::Cancel, "Annulla", cb(Messaggio::Annulla(id))),
            ],
            Stato::InAttesa | Stato::InPausa => vec![
                Self::pulsante_con(
                    FontIcon::new().glyph("\u{E70E}"),
                    "Sposta su",
                    cb(Messaggio::Sposta(id, true)),
                ),
                Self::pulsante_con(
                    FontIcon::new().glyph("\u{E70D}"),
                    "Sposta giù",
                    cb(Messaggio::Sposta(id, false)),
                ),
                if s.stato == Stato::InPausa {
                    Self::pulsante(Symbol::Play, "Riprendi", cb(Messaggio::Riprendi(id)))
                } else {
                    Self::pulsante(Symbol::Pause, "Pausa", cb(Messaggio::Pausa(id)))
                },
                Self::pulsante(Symbol::Cancel, "Annulla", cb(Messaggio::Annulla(id))),
            ],
            Stato::Finito(p) => vec![
                if libreria::e_video(p) {
                    Self::pulsante(Symbol::Play, "Guarda", cb(Messaggio::Leggi(id)))
                } else {
                    Self::pulsante(Symbol::View, "Leggi", cb(Messaggio::Leggi(id)))
                },
                Self::pulsante(
                    Symbol::Folder,
                    "Mostra in Esplora file",
                    cb(Messaggio::Apri(id)),
                ),
                togli(),
            ],
            _ => vec![
                Self::pulsante(Symbol::Refresh, "Riprova", cb(Messaggio::Riprova(id))),
                togli(),
            ],
        };
        // Il log dettagliato di questo scarico, appena c'è.
        if s.log.is_some() && !matches!(s.stato, Stato::InAttesa | Stato::InCorso) {
            azioni.insert(
                0,
                Self::pulsante(Symbol::Document, "Apri il log", cb(Messaggio::ApriLog(id))),
            );
        }

        // Mentre aspetta o scarica si vede da quale sito.
        let dal_sito = s
            .icona
            .as_ref()
            .filter(|_| matches!(s.stato, Stato::InAttesa | Stato::InCorso));
        let copertina: View = match (&s.copertina, dal_sito) {
            (Some(byte), _) => immagine(byte),
            (None, Some(byte)) => Border::new()
                .background(colore)
                .content(
                    Image::new()
                        .source_data(EncodedImage::new(byte.clone()))
                        .width(32.0)
                        .height(32.0)
                        .horizontal_alignment(HorizontalAlignment::Center)
                        .vertical_alignment(VerticalAlignment::Center),
                )
                .into(),
            (None, None) => Border::new()
                .background(colore)
                .content(
                    SymbolIcon::new()
                        .symbol(icona)
                        .horizontal_alignment(HorizontalAlignment::Center)
                        .vertical_alignment(VerticalAlignment::Center),
                )
                .into(),
        };

        Border::new()
            .background(ThemeBrush::CardBackground)
            .border_brush(ThemeBrush::CardStroke)
            .border_thickness(Thickness::uniform(1.0))
            .corner_radius(CornerRadius::uniform(8.0))
            .padding(Thickness::uniform(10.0))
            .content(
                Grid::new()
                    .columns([GridLength::Auto, GridLength::STAR, GridLength::Auto])
                    .column_spacing(12.0)
                    .children((
                        Border::new()
                            .width(48.0)
                            .height(64.0)
                            .corner_radius(CornerRadius::uniform(4.0))
                            .content(copertina),
                        StackPanel::new()
                            .spacing(2.0)
                            .vertical_alignment(VerticalAlignment::Center)
                            .grid_column(1)
                            .keyed_children(
                                centro
                                    .into_iter()
                                    .enumerate()
                                    .map(|(i, v)| (i as u64, v))
                                    .collect::<Vec<_>>(),
                            ),
                        StackPanel::new()
                            .orientation(Orientation::Horizontal)
                            .vertical_alignment(VerticalAlignment::Center)
                            .grid_column(2)
                            .keyed_children(
                                azioni
                                    .into_iter()
                                    .enumerate()
                                    .map(|(i, v)| (i as u64, v))
                                    .collect::<Vec<_>>(),
                            ),
                    )),
            )
            .into()
    }

    /// Le copertine di quello che è già scaricato, raccolte per sito in riquadri richiudibili.
    fn griglia(&self, vista: &mut ViewContext<Self>) -> View {
        let Some(libreria) = &self.libreria else {
            return ProgressRing::new()
                .is_active(true)
                .margin(Thickness::new(0.0, 48.0, 0.0, 0.0))
                .into();
        };
        if libreria.is_empty() {
            return vuoto(
                "Ancora nessun fumetto",
                "Quelli scaricati nella cartella di salvataggio compaiono qui.",
            );
        }
        // I siti nell'ordine dell'ultimo scarico: la libreria è già dal più recente.
        let mut gruppi: Vec<(&str, Vec<(u64, View)>)> = Vec::new();
        let cercato = self.cerca.trim().to_lowercase();
        for (i, f) in libreria.iter().enumerate() {
            if !f.titolo.to_lowercase().contains(&cercato) {
                continue;
            }
                let copertina: View = match &f.copertina {
                    Some(byte) => immagine(byte),
                    None => Border::new()
                        .background(Color::argb(40, 128, 128, 128))
                        .content(
                            SymbolIcon::new()
                                .symbol(Symbol::Pictures)
                                .horizontal_alignment(HorizontalAlignment::Center)
                                .vertical_alignment(VerticalAlignment::Center),
                        )
                        .into(),
                };
                let cella: View = Button::new()
                    .style(ButtonStyle::Subtle)
                    .on_click(vista.message(Messaggio::ApriFumetto(i)))
                    .automation_name(f.titolo.as_str())
                    .content(
                        StackPanel::new().spacing(6.0).children((
                            Border::new()
                                .width(124.0)
                                .height(172.0)
                                .corner_radius(CornerRadius::uniform(6.0))
                                .content(copertina),
                            TextBlock::new()
                                .text(f.titolo.clone())
                                .font_size(12.0)
                                .width(124.0)
                                .text_wrapping(TextWrapping::Wrap)
                                .text_trimming(TextTrimming::CharacterEllipsis)
                                .max_lines(2),
                        )),
                    )
                    .tooltip(f.percorso.display().to_string());
            let cella = (i as u64, cella);
            match gruppi.iter_mut().find(|(s, _)| *s == f.sito) {
                Some((_, celle)) => celle.push(cella),
                None => gruppi.push((&f.sito, vec![cella])),
            }
        }
        let riquadri: Vec<(u64, View)> = gruppi
            .into_iter()
            .enumerate()
            .map(|(n, (sito, celle))| {
                let icona: View = libreria
                    .iter()
                    .find(|f| f.sito == sito)
                    .and_then(|f| f.icona.as_ref())
                    .map_or_else(View::empty, |byte| {
                        Border::new()
                            .width(20.0)
                            .height(20.0)
                            .content(immagine(byte))
                            .into()
                    });
                let titolo = StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(8.0)
                    .children((
                        icona,
                        TextBlock::new()
                            .text(format!("{sito} ({})", celle.len()))
                            .font_weight(FontWeight::SEMI_BOLD),
                    ));
                let dentro = VariableSizedWrapGrid::new()
                    .orientation(Orientation::Horizontal)
                    .item_width(144.0)
                    .item_height(232.0)
                    .keyed_children(celle);
                let nome = sito.to_string();
                let riquadro: View = Expander::new()
                    .is_expanded(!cercato.is_empty() || !self.chiusi.contains(sito))
                    .on_is_expanded_changed(
                        vista.callback(move |aperto| Messaggio::Gruppo(nome.clone(), aperto)),
                    )
                    .horizontal_alignment(HorizontalAlignment::Stretch)
                    .margin(Thickness::new(0.0, 0.0, 0.0, 8.0))
                    .slots([
                        SlotView::new(ExpanderSlot::Header, titolo),
                        SlotView::new(ExpanderSlot::Content, dentro),
                    ]);
                (n as u64, riquadro)
            })
            .collect();
        let niente: View = if riquadri.is_empty() {
            TextBlock::new()
                .text("Nessun titolo corrisponde")
                .opacity(0.65)
                .into()
        } else {
            View::empty()
        };
        StackPanel::new().spacing(8.0).children((
            TextBox::new()
                .text(self.cerca.clone())
                .placeholder_text("Cerca per titolo")
                .on_text_changed(vista.callback(Messaggio::Cerca)),
            niente,
            StackPanel::new().keyed_children(riquadri),
        ))
    }

    /// I siti che sappiamo leggere, a griglia: testi da selezionare e collegamento da cliccare.
    fn siti_dialogo(&self, vista: &mut ViewContext<Self>) -> View {
        let testo = |t: String, corpo: f64, righe: i32| {
            TextBlock::new()
                .text(t)
                .font_size(corpo)
                .is_text_selection_enabled(true)
                .text_wrapping(TextWrapping::Wrap)
                .text_trimming(TextTrimming::CharacterEllipsis)
                .max_lines(righe)
        };
        let schede: Vec<View> = siti()
            .iter()
            .map(|s| {
                let indirizzo = s.indirizzo().to_string();
                let breve = indirizzo
                    .trim_start_matches("https://")
                    .trim_start_matches("www.")
                    .trim_end_matches('/')
                    .to_string();
                let scheda: View = Border::new()
                    .margin(Thickness::new(0.0, 0.0, 8.0, 8.0))
                    .padding(Thickness::new(10.0, 8.0, 10.0, 8.0))
                    .corner_radius(6.0)
                    .background(ThemeBrush::CardBackground)
                    .content(StackPanel::new().spacing(2.0).children((
                        testo(s.nome().to_string(), 14.0, 1).font_weight(FontWeight::SEMI_BOLD),
                        testo(s.cosa_scarica().to_string(), 12.0, 2),
                        HyperlinkButton::new()
                            .on_click(vista.message(Messaggio::ApriIndirizzo(indirizzo.clone())))
                            .content(breve)
                            ,
                        testo(format!("Esempio: {}", s.esempio()), 11.0, 3)
                            .opacity(0.65)
                            ,
                    )))
                    .into();
                scheda
            })
            .collect();
        // Due schede per riga. (Attenzione: con un `.tooltip()` in questo dialogo il programma
        // si chiudeva all'avvio.)
        let mut righe: Vec<(u64, View)> = Vec::new();
        let mut schede = schede.into_iter();
        while let Some(prima) = schede.next() {
            let seconda = schede.next().unwrap_or_else(View::empty);
            let riga: View = Grid::new()
                .columns([GridLength::STAR, GridLength::STAR])
                .width(496.0)
                .children((prima, Border::new().grid_column(1).content(seconda)))
                .into();
            righe.push((righe.len() as u64, riga));
        }
        ContentDialog::new()
            .is_open(self.siti_aperti)
            .title("Siti supportati")
            .close_button_text("Chiudi")
            .on_closed(vista.callback(|_| Messaggio::ChiudiSiti))
            .content(
                ScrollViewer::new()
                    .max_height(420.0)
                    .content(StackPanel::new().keyed_children(righe)),
            )
            .into()
    }

    fn impostazioni_dialogo(&self, vista: &mut ViewContext<Self>) -> View {
        let formato = match self.impostazioni.formato {
            None => 0,
            Some(Formato::Cartella) => 1,
            Some(Formato::Cbr) => 2,
        };
        let titolo = |t: &str| TextBlock::new().text(t).font_weight(FontWeight::SEMI_BOLD);
        let nota = |t: &str| {
            TextBlock::new()
                .text(t)
                .font_size(12.0)
                .text_wrapping(TextWrapping::Wrap)
                .max_width(380.0)
                .horizontal_alignment(HorizontalAlignment::Left)
        };
        ContentDialog::new()
            .is_open(self.impostazioni_aperte)
            .title("Impostazioni")
            .close_button_text("Chiudi")
            .on_closed(vista.callback(|_| Messaggio::ChiudiImpostazioni))
            .content(StackPanel::new().spacing(8.0).children((
                titolo("Sempre in primo piano"),
                ToggleSwitch::new()
                    .is_on(self.impostazioni.in_primo_piano)
                    .on_toggled(vista.callback(Messaggio::PrimoPiano)),
                nota("La finestra resta sopra le altre."),
                titolo("Cartella di salvataggio"),
                Grid::new()
                    .columns([GridLength::STAR, GridLength::Auto])
                    .column_spacing(6.0)
                    .children((
                        TextBox::new()
                            .text(self.impostazioni.cartella.display().to_string())
                            .on_text_changed(vista.callback(Messaggio::Cartella))
                            .grid_column(0),
                        Button::new()
                            .grid_column(1)
                            .on_click(vista.message(Messaggio::Sfoglia))
                            .content("Sfoglia…"),
                    )),
                titolo("Formato"),
                ComboBox::new()
                    .items_source(FORMATI)
                    .selected_index(formato)
                    .on_selection_changed(vista.callback(Messaggio::Formato)),
                nota("Automatico: 4chan e freexcafe in una cartella, gli altri siti in un file CBR."),
                titolo("Cookie di e-hentai (facoltativo)"),
                TextBox::new()
                    .text(self.impostazioni.cookie_ehentai.clone().unwrap_or_default())
                    .placeholder_text("ipb_member_id=…; ipb_pass_hash=…; sk=…")
                    .on_text_changed(
                        vista.callback(Messaggio::Cookie),
                    ),
                nota("Restano solo in questo PC, nel file delle impostazioni."),
            )))
            .into()
    }
}

impl Component for Pescatore {
    type Input = ();
    type Message = Messaggio;

    fn create(_: &(), contesto: &ComponentContext<Self>) -> Self {
        Self::tick(contesto);
        Pescatore {
            coda: Coda::default(),
            scarichi: Vec::new(),
            ferma: false,
            completati: false,
            libreria: None,
            chiusi: Default::default(),
            cerca: String::new(),
            finiti: 0,
            impostazioni: Impostazioni::carica(),
            indirizzo: String::new(),
            errore: None,
            impostazioni_aperte: false,
            siti_aperti: false,
            finestra_pronta: false,
            appunti: Appunti::nuovi(),
            vassoio: None,
        }
    }

    fn update(&mut self, messaggio: Messaggio, contesto: &ComponentContext<Self>) {
        match messaggio {
            Messaggio::Tick => {
                // Al primo giro la finestra esiste di sicuro.
                if !self.finestra_pronta {
                    self.finestra_pronta = true;
                    icona::applica();
                    // Anche se è nascosta vicino all'orologio, un altro avvio la riapre.
                    rustbox::unica::aggancia(|_| vassoio::mostra());
                    self.vassoio = Vassoio::crea();
                    if self.impostazioni.in_primo_piano {
                        primopiano::imposta(true);
                    }
                }
                // Nella barra di sistema si avvisa; con la finestra aperta basta la barra.
                let nascosta = self.vassoio.is_some() && vassoio::nascondi_se_ridotta();
                if let Some(indirizzi) = self.appunti.novita() {
                    if nascosta {
                        avviso::mostra(indirizzi.clone());
                    }
                    self.indirizzo = indirizzi;
                    self.errore = None;
                }
                if let Some(indirizzi) = avviso::da_pescare() {
                    self.indirizzo = indirizzi;
                    self.aggiungi();
                }
                match self.vassoio.as_ref().and_then(Vassoio::richiesta) {
                    Some(Richiesta::Apri) => vassoio::mostra(),
                    Some(Richiesta::Esci) => std::process::exit(0),
                    None => {}
                }
                (self.scarichi, self.ferma) = self.coda.foto();
                let finiti = self
                    .scarichi
                    .iter()
                    .filter(|s| matches!(s.stato, Stato::Finito(_)))
                    .count();
                if finiti > self.finiti && self.completati {
                    self.carica_libreria(contesto);
                }
                self.finiti = finiti;
                Self::tick(contesto);
            }
            Messaggio::Indirizzo(t) => self.indirizzo = t,
            Messaggio::Aggiungi => {
                self.aggiungi();
                (self.scarichi, self.ferma) = self.coda.foto();
            }
            Messaggio::Annulla(id) => self.coda.annulla(id),
            Messaggio::Pausa(id) => self.coda.pausa(id),
            Messaggio::Riprendi(id) => self.coda.riprendi(id),
            Messaggio::PausaTutto => self.coda.pausa_tutto(),
            Messaggio::RiprendiTutto => self.coda.riprendi_tutto(),
            Messaggio::Salta => self.coda.salta(),
            Messaggio::Sposta(id, su) => {
                self.coda.sposta(id, su);
                (self.scarichi, self.ferma) = self.coda.foto();
            }
            Messaggio::Vista(testo) => {
                self.completati = testo.is_some_and(|t| t.starts_with("Completati"));
                if self.completati {
                    self.carica_libreria(contesto);
                }
            }
            Messaggio::Libreria(l) => self.libreria = Some(l),
            Messaggio::Cerca(testo) => self.cerca = testo,
            // Mentre si cerca i riquadri stanno tutti aperti: non è una scelta da ricordare.
            Messaggio::Gruppo(..) if !self.cerca.is_empty() => {}
            Messaggio::Gruppo(sito, aperto) => {
                if aperto {
                    self.chiusi.remove(&sito);
                } else {
                    self.chiusi.insert(sito);
                }
            }
            Messaggio::ApriFumetto(i) => {
                if let Some(f) = self.libreria.iter().flatten().nth(i) {
                    leggi(&f.percorso);
                }
            }
            Messaggio::ChiudiErrore => self.errore = None,
            Messaggio::Riprova(id) => self.coda.riprova(id),
            Messaggio::Rimuovi(id) => self.coda.rimuovi(id),
            Messaggio::TogliCompletati => {
                self.coda.togli_completati();
                (self.scarichi, self.ferma) = self.coda.foto();
            }
            Messaggio::ApriLog(id) => {
                if let Some(p) = self
                    .scarichi
                    .iter()
                    .find(|s| s.id == id)
                    .and_then(|s| s.log.clone())
                {
                    // Si apre col programma dei file di testo (il Blocco note, di solito).
                    let _ = std::process::Command::new("explorer").arg(p).spawn();
                }
            }
            Messaggio::Leggi(id) => {
                if let Some(Stato::Finito(p)) =
                    self.scarichi.iter().find(|s| s.id == id).map(|s| &s.stato)
                {
                    leggi(p);
                }
            }
            Messaggio::Apri(id) => {
                if let Some(Stato::Finito(p)) =
                    self.scarichi.iter().find(|s| s.id == id).map(|s| &s.stato)
                {
                    mostra_in_esplora(p);
                }
            }
            Messaggio::ApriCartella => {
                let _ = std::fs::create_dir_all(&self.impostazioni.cartella);
                mostra_in_esplora(&self.impostazioni.cartella);
            }
            Messaggio::ApriImpostazioni => self.impostazioni_aperte = true,
            Messaggio::ApriSiti => self.siti_aperti = true,
            Messaggio::ChiudiSiti => self.siti_aperti = false,
            // Lo apre il browser predefinito.
            Messaggio::ApriIndirizzo(indirizzo) => {
                let _ = std::process::Command::new("explorer").arg(indirizzo).spawn();
            }
            Messaggio::ChiudiImpostazioni => self.impostazioni_aperte = false,
            Messaggio::Cartella(t) => {
                if !t.trim().is_empty() {
                    self.impostazioni.cartella = t.trim().into();
                    self.impostazioni.salva();
                }
            }
            // La finestra di scelta gira su un altro thread: dentro il ciclo della finestra la farebbe rientrare in sé stessa.
            Messaggio::Sfoglia => {
                contesto.spawn_background(|_| {
                    Messaggio::Scelta(
                        rfd::FileDialog::new()
                            .set_title("Cartella di salvataggio")
                            .pick_folder(),
                    )
                });
            }
            Messaggio::Scelta(Some(p)) => {
                self.impostazioni.cartella = p;
                self.impostazioni.salva();
            }
            Messaggio::Scelta(None) => {}
            Messaggio::Formato(i) => {
                self.impostazioni.formato = match i {
                    Some(1) => Some(Formato::Cartella),
                    Some(2) => Some(Formato::Cbr),
                    _ => None,
                };
                self.impostazioni.salva();
            }
            Messaggio::PrimoPiano(si) => {
                self.impostazioni.in_primo_piano = si;
                primopiano::imposta(si);
                self.impostazioni.salva();
            }
            Messaggio::Cookie(t) => {
                self.impostazioni.cookie_ehentai =
                    Some(t.trim().to_string()).filter(|c| !c.is_empty());
                self.impostazioni.salva();
            }
        }
    }

    fn view(&self, _: &(), vista: &mut ViewContext<Self>) -> View {
        let percento = self
            .scarichi
            .iter()
            .find(|s| s.stato == Stato::InCorso && s.totale > 0)
            .map(|s| s.fatte * 100 / s.totale);
        vista.window_title(match percento {
            Some(p) => format!("Pescatore · {p}%"),
            None => "Pescatore".into(),
        });
        vista.window_visuals(
            WindowVisuals::new()
                .client_size(660.0, 640.0)
                .backdrop(WindowBackdrop::Mica),
        );

        let in_alto = Grid::new()
            .grid_row(0)
            .columns([GridLength::STAR, GridLength::Auto])
            .column_spacing(8.0)
            .children((
                TextBox::new()
                    .text(self.indirizzo.clone())
                    .placeholder_text("Incolla l'indirizzo di una galleria o di un thread")
                    .on_text_changed(vista.callback(Messaggio::Indirizzo))
                    .vertical_alignment(VerticalAlignment::Center)
                    .grid_column(0),
                Button::new()
                    .style(ButtonStyle::Accent)
                    .grid_column(1)
                    .on_click(vista.message(Messaggio::Aggiungi))
                    .automation_name("Pesca")
                    .content(
                        StackPanel::new()
                            .orientation(Orientation::Horizontal)
                            .spacing(6.0)
                            .children((
                                SymbolIcon::new().symbol(Symbol::Download),
                                TextBlock::new().text("Pesca"),
                            )),
                    ),
            ));

        let errore: View = match &self.errore {
            Some(e) => InfoBar::new()
                .severity(InfoBarSeverity::Error)
                .title("Indirizzo non riconosciuto")
                .message(e.clone())
                .is_open(true)
                .is_closable(true)
                .on_closed(vista.callback(|_| Messaggio::ChiudiErrore))
                .into(),
            None => View::empty(),
        };

        let conta = |f: fn(&Stato) -> bool| self.scarichi.iter().filter(|s| f(&s.stato)).count();
        let in_attesa = conta(|s| *s == Stato::InAttesa);
        let in_corso = conta(|s| *s == Stato::InCorso);
        let in_pausa = conta(|s| *s == Stato::InPausa);
        let completati = conta(|s| matches!(s, Stato::Finito(_)));

        // I comandi di tutta la coda, solo quando servono.
        let mut comandi: Vec<View> = Vec::new();
        if !self.completati {
            if self.ferma || (in_pausa > 0 && in_corso == 0) {
                comandi.push(Self::comando(
                    Symbol::Play,
                    "Riprendi tutto",
                    vista.message(Messaggio::RiprendiTutto),
                ));
            } else if in_corso + in_attesa > 0 {
                comandi.push(Self::comando(
                    Symbol::Pause,
                    "Pausa tutto",
                    vista.message(Messaggio::PausaTutto),
                ));
            }
            if in_corso > 0 && in_attesa > 0 {
                comandi.push(Self::comando(
                    Symbol::Next,
                    "Salta",
                    vista.message(Messaggio::Salta),
                ));
            }
            if completati > 0 {
                comandi.push(Self::comando(
                    Symbol::Clear,
                    &format!("Togli completati ({completati})"),
                    vista.message(Messaggio::TogliCompletati),
                ));
            }
        }

        let attivi = in_attesa + in_corso + in_pausa;
        let schede = Grid::new()
            .grid_row(2)
            .columns([GridLength::Auto, GridLength::STAR])
            .children((
                SelectorBar::new()
                    .on_selected_text_changed(vista.callback(Messaggio::Vista))
                    .collection_slot(
                        SelectorBarSlot::Items,
                        [
                            (
                                0u64,
                                View::from(
                                    SelectorBarItem::new()
                                        .text(if attivi > 0 {
                                            format!("Coda ({attivi})")
                                        } else {
                                            "Coda".to_string()
                                        })
                                        .is_selected(!self.completati),
                                ),
                            ),
                            (
                                1u64,
                                View::from(
                                    SelectorBarItem::new()
                                        .text("Completati")
                                        .is_selected(self.completati),
                                ),
                            ),
                        ],
                    ),
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .horizontal_alignment(HorizontalAlignment::Right)
                    .vertical_alignment(VerticalAlignment::Center)
                    .grid_column(1)
                    .keyed_children(
                        comandi
                            .into_iter()
                            .enumerate()
                            .map(|(i, v)| (i as u64, v))
                            .collect::<Vec<_>>(),
                    ),
            ));

        let contenuto: View = if self.completati {
            self.griglia(vista)
        } else if self.scarichi.is_empty() {
            vuoto(
                "Nessuno scarico",
                "Copia l'indirizzo di una galleria: Pescatore lo mette qui sopra da solo.",
            )
        } else {
            StackPanel::new()
                .spacing(8.0)
                .keyed_children(
                    self.scarichi
                        .iter()
                        .map(|s| (s.id, self.scheda(s, vista)))
                        .collect::<Vec<_>>(),
                )
                .into()
        };

        let in_basso = Grid::new()
            .grid_row(4)
            .columns([GridLength::STAR, GridLength::Auto])
            .children((
                HyperlinkButton::new()
                    .on_click(vista.message(Messaggio::ApriCartella))
                    .vertical_alignment(VerticalAlignment::Center)
                    .grid_column(0)
                    .content(
                        StackPanel::new()
                            .orientation(Orientation::Horizontal)
                            .spacing(6.0)
                            .children((
                                SymbolIcon::new().symbol(Symbol::Folder),
                                TextBlock::new()
                                    .text(self.impostazioni.cartella.display().to_string()),
                            )),
                    ),
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .grid_column(1)
                    .children((
                        Self::pulsante(
                            Symbol::World,
                            "Siti supportati",
                            vista.message(Messaggio::ApriSiti),
                        ),
                        Self::pulsante(
                            Symbol::Setting,
                            "Impostazioni",
                            vista.message(Messaggio::ApriImpostazioni),
                        ),
                    )),
            ));

        // Niente sfondo: dietro c'è il Mica della finestra.
        Border::new()
            .padding(Thickness::new(16.0, 14.0, 16.0, 10.0))
            .content(
                Grid::new()
                    .rows([
                        GridLength::Auto,
                        GridLength::Auto,
                        GridLength::Auto,
                        GridLength::STAR,
                        GridLength::Auto,
                    ])
                    .row_spacing(10.0)
                    .children((
                        in_alto,
                        StackPanel::new().grid_row(1).children((errore,)),
                        schede,
                        ScrollViewer::new().grid_row(3).content(contenuto),
                        in_basso,
                        self.impostazioni_dialogo(vista),
                        self.siti_dialogo(vista),
                    )),
            )
    }
}

impl Pescatore {
    /// Ogni quarto di secondo si rilegge lo stato degli scarichi.
    fn tick(contesto: &ComponentContext<Self>) {
        contesto.spawn_background(|_| {
            std::thread::sleep(Duration::from_millis(250));
            Messaggio::Tick
        });
    }
}

pub fn avvia() {
    // Un solo Pescatore (salvo scelta diversa in Plancia): un altro avvio mostra quello aperto.
    if rustbox::impostazioni::una_copia(&rustbox::impostazioni::Ini::di("pescatore", "Pescatore"))
        && rustbox::unica::passata_a_quella_aperta("pescatore", &[])
    {
        return;
    }
    // Due finestre: Pescatore e l'avviso, nascosto finché non serve.
    let finestre = [
        View::component::<Pescatore>(()),
        View::component::<Avviso>(()),
    ];
    if let Err(e) = App::run_windows(finestre) {
        eprintln!("Impossibile aprire la finestra: {e}");
    }
}
