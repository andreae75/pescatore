//! La finestra: indirizzo in alto, coda degli scarichi al centro, cartella e impostazioni in fondo.

use std::path::{Path, PathBuf};
use std::time::Duration;

use pescatore_nucleo::sito::siti;
use pescatore_nucleo::{Formato, Impostazioni, formatta_byte, formatta_durata, formatta_velocita};
use windows_reactor::*;

use crate::appunti::Appunti;
use crate::coda::{Coda, Scarico, Stato};
use crate::{icona, primopiano};

const FORMATI: [&str; 3] = ["Automatico", "Cartella", "File CBR"];

#[derive(Clone)]
enum Messaggio {
    Tick,
    Indirizzo(String),
    Aggiungi,
    Annulla(u64),
    Riprova(u64),
    Rimuovi(u64),
    TogliCompletati,
    Apri(u64),
    ApriLog(u64),
    ApriCartella,
    ApriImpostazioni,
    ApriSiti,
    ChiudiSiti,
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
    impostazioni: Impostazioni,
    indirizzo: String,
    errore: Option<String>,
    impostazioni_aperte: bool,
    siti_aperti: bool,
    finestra_pronta: bool,
    appunti: Appunti,
}

/// Apre Esplora file sulla cartella, o sul file `.cbr` selezionato.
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

fn riquadro(icona: Symbol, colore: Color) -> View {
    Border::new()
        .width(34.0)
        .height(34.0)
        .corner_radius(CornerRadius::uniform(8.0))
        .background(colore)
        .content(
            SymbolIcon::new()
                .symbol(icona)
                .horizontal_alignment(HorizontalAlignment::Center)
                .vertical_alignment(VerticalAlignment::Center),
        )
        .into()
}

impl Pescatore {
    fn pulsante(icona: Symbol, descrizione: &str, al_clic: Callback<()>) -> View {
        Button::new()
            .style(ButtonStyle::Subtle)
            .on_click(al_clic)
            .automation_name(descrizione)
            .content(SymbolIcon::new().symbol(icona))
            .tooltip(descrizione)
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

    fn riga(&self, s: &Scarico, vista: &mut ViewContext<Self>) -> View {
        let id = s.id;
        let (icona, colore) = match &s.stato {
            Stato::InAttesa => (Symbol::Clock, Color::argb(40, 128, 128, 128)),
            Stato::InCorso => (Symbol::Download, Color::argb(60, 0, 120, 212)),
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
                "{} immagini · {} in {} ({}) · {}",
                s.totale,
                formatta_byte(s.statistiche.byte),
                formatta_durata(s.statistiche.trascorsi),
                formatta_velocita(s.statistiche.velocita_media()),
                p.file_name().unwrap_or_default().to_string_lossy()
            ),
            Stato::ConErrori(_, n) => {
                format!("{n} immagini mancanti: la cartella resta, puoi riprovare")
            }
            Stato::Annullato => "annullato".into(),
            Stato::Fallito(e) => e.clone(),
        };
        let sotto = format!("{} · {dettaglio}", s.sito);

        let mut centro: Vec<View> = vec![
            TextBlock::new()
                .text(nome.clone())
                .font_weight(FontWeight::SEMI_BOLD)
                .text_trimming(TextTrimming::CharacterEllipsis)
                .max_lines(1)
                .into(),
            TextBlock::new()
                .text(sotto)
                .font_size(12.0)
                .text_trimming(TextTrimming::CharacterEllipsis)
                .max_lines(1)
                .into(),
        ];
        if s.stato == Stato::InCorso && s.statistiche.totale > 0 {
            let st = &s.statistiche;
            let totale = st
                .byte_stimati
                .map_or(String::new(), |t| format!(" di ~{}", formatta_byte(t)));
            let manca = st.mancanti.map_or("…".to_string(), formatta_durata);
            let gia = if st.saltate > 0 {
                format!(" ({} già presenti)", st.saltate)
            } else {
                String::new()
            };
            // Come nella finestra di Internet Download Manager: scaricato, velocità, tempo, ripresa.
            let riga = |testo: String| -> View {
                TextBlock::new()
                    .text(testo)
                    .font_size(12.0)
                    .text_trimming(TextTrimming::CharacterEllipsis)
                    .max_lines(1)
                    .into()
            };
            centro.push(riga(format!(
                "{} di {} immagini ({:.0}%) · {}{totale}",
                st.fatte(),
                st.totale,
                st.percentuale(),
                formatta_byte(st.byte)
            )));
            centro.push(riga(format!(
                "{} · mancano {manca} · ripresa: sì{gia}",
                formatta_velocita(st.velocita)
            )));
        }
        if s.stato == Stato::InCorso {
            centro.push(
                ProgressBar::new()
                    .minimum(0.0)
                    .maximum(s.totale.max(1) as f64)
                    .value(s.fatte as f64)
                    .is_indeterminate(s.totale == 0)
                    .into(),
            );
        }

        let mut azioni: Vec<View> = match &s.stato {
            Stato::InAttesa | Stato::InCorso => vec![Self::pulsante(
                Symbol::Cancel,
                "Annulla",
                vista.callback(move |()| Messaggio::Annulla(id)),
            )],
            Stato::Finito(_) => vec![
                Self::pulsante(
                    Symbol::Folder,
                    "Mostra in Esplora file",
                    vista.callback(move |()| Messaggio::Apri(id)),
                ),
                Self::pulsante(
                    Symbol::Clear,
                    "Togli dall'elenco",
                    vista.callback(move |()| Messaggio::Rimuovi(id)),
                ),
            ],
            _ => vec![
                Self::pulsante(
                    Symbol::Refresh,
                    "Riprova",
                    vista.callback(move |()| Messaggio::Riprova(id)),
                ),
                Self::pulsante(
                    Symbol::Clear,
                    "Togli dall'elenco",
                    vista.callback(move |()| Messaggio::Rimuovi(id)),
                ),
            ],
        };
        // Il log dettagliato di questo scarico, appena c'è.
        if s.log.is_some() && s.stato != Stato::InAttesa {
            azioni.insert(
                0,
                Self::pulsante(
                    Symbol::Document,
                    "Apri il log",
                    vista.callback(move |()| Messaggio::ApriLog(id)),
                ),
            );
        }

        Grid::new()
            .columns([GridLength::Auto, GridLength::STAR, GridLength::Auto])
            .column_spacing(10.0)
            .margin(Thickness::new(0.0, 6.0, 0.0, 6.0))
            .children((
                riquadro(icona, colore),
                StackPanel::new()
                    .spacing(2.0)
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
                    .grid_column(2)
                    .keyed_children(
                        azioni
                            .into_iter()
                            .enumerate()
                            .map(|(i, v)| (i as u64, v))
                            .collect::<Vec<_>>(),
                    ),
            ))
            .into()
    }

    /// L'elenco dei siti che sappiamo leggere, ognuno con il suo collegamento.
    fn siti_dialogo(&self, vista: &mut ViewContext<Self>) -> View {
        let voci: Vec<(u64, View)> = siti()
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let riga: View = StackPanel::new()
                    .spacing(1.0)
                    .margin(Thickness::new(0.0, 0.0, 0.0, 10.0))
                    .children((
                        TextBlock::new()
                            .text(s.nome())
                            .font_weight(FontWeight::SEMI_BOLD),
                        TextBlock::new().text(s.cosa_scarica()).font_size(12.0),
                        // Il collegamento si apre nel browser; se l'indirizzo non va bene, resta il testo.
                        HyperlinkButton::new()
                            .navigate_uri(s.indirizzo())
                            .map(|b| b.content(s.indirizzo()))
                            .unwrap_or_else(|_| TextBlock::new().text(s.indirizzo()).into()),
                        TextBlock::new()
                            .text(format!("Esempio: {}", s.esempio()))
                            .font_size(11.0)
                            .opacity(0.65)
                            .text_wrapping(TextWrapping::Wrap)
                            .max_width(420.0),
                    ))
                    .into();
                (i as u64, riga)
            })
            .collect();
        ContentDialog::new()
            .is_open(self.siti_aperti)
            .title("Siti supportati")
            .close_button_text("Chiudi")
            .on_closed(vista.callback(|_| Messaggio::ChiudiSiti))
            .content(
                ScrollViewer::new()
                    .max_height(380.0)
                    .content(StackPanel::new().keyed_children(voci)),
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
            impostazioni: Impostazioni::carica(),
            indirizzo: String::new(),
            errore: None,
            impostazioni_aperte: false,
            siti_aperti: false,
            finestra_pronta: false,
            appunti: Appunti::nuovi(),
        }
    }

    fn update(&mut self, messaggio: Messaggio, contesto: &ComponentContext<Self>) {
        match messaggio {
            Messaggio::Tick => {
                // Al primo giro la finestra esiste di sicuro.
                if !self.finestra_pronta {
                    self.finestra_pronta = true;
                    icona::applica();
                    if self.impostazioni.in_primo_piano {
                        primopiano::imposta(true);
                    }
                }
                if let Some(indirizzi) = self.appunti.novita() {
                    self.indirizzo = indirizzi;
                    self.errore = None;
                }
                self.scarichi = self.coda.foto();
                Self::tick(contesto);
            }
            Messaggio::Indirizzo(t) => self.indirizzo = t,
            Messaggio::Aggiungi => {
                self.aggiungi();
                self.scarichi = self.coda.foto();
            }
            Messaggio::Annulla(id) => self.coda.annulla(id),
            Messaggio::Riprova(id) => self.coda.riprova(id),
            Messaggio::Rimuovi(id) => self.coda.rimuovi(id),
            Messaggio::TogliCompletati => {
                self.coda.togli_completati();
                self.scarichi = self.coda.foto();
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
        vista.window_title("Pescatore");
        vista.window_visuals(WindowVisuals::new().client_size(600.0, 560.0));

        let in_alto = Grid::new()
            .grid_row(0)
            .columns([GridLength::STAR, GridLength::Auto])
            .column_spacing(8.0)
            .children((
                TextBox::new()
                    .text(self.indirizzo.clone())
                    .placeholder_text("Incolla l'indirizzo di una galleria o di un thread")
                    .on_text_changed(vista.callback(Messaggio::Indirizzo))
                    .grid_column(0),
                Button::new()
                    .style(ButtonStyle::Accent)
                    .grid_column(1)
                    .on_click(vista.message(Messaggio::Aggiungi))
                    .content("Aggiungi"),
            ));

        let errore: View = match &self.errore {
            Some(e) => TextBlock::new()
                .text(e.clone())
                .font_size(12.0)
                .foreground(ThemeBrush::SystemCritical)
                .text_wrapping(TextWrapping::Wrap)
                .into(),
            None => View::empty(),
        };

        let elenco: View = if self.scarichi.is_empty() {
            TextBlock::new()
                .text("Nessuno scarico. Incolla un indirizzo qui sopra.")
                .foreground(ThemeBrush::PrimaryText)
                .opacity(0.6)
                .margin(Thickness::new(0.0, 24.0, 0.0, 0.0))
                .into()
        } else {
            StackPanel::new()
                .keyed_children(
                    self.scarichi
                        .iter()
                        .map(|s| (s.id, self.riga(s, vista)))
                        .collect::<Vec<_>>(),
                )
                .into()
        };

        // C'è solo quando c'è qualcosa da togliere.
        let completati = self
            .scarichi
            .iter()
            .filter(|s| matches!(s.stato, Stato::Finito(_)))
            .count();
        let togli: View = if completati > 0 {
            Button::new()
                .on_click(vista.message(Messaggio::TogliCompletati))
                .margin(Thickness::new(0.0, 0.0, 8.0, 0.0))
                .content(format!("Togli completati ({completati})"))
        } else {
            StackPanel::new().into()
        };

        let in_basso = Grid::new()
            .grid_row(3)
            .columns([GridLength::STAR, GridLength::Auto])
            .children((
                HyperlinkButton::new()
                    .on_click(vista.message(Messaggio::ApriCartella))
                    .vertical_alignment(VerticalAlignment::Center)
                    .grid_column(0)
                    .content(self.impostazioni.cartella.display().to_string()),
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .grid_column(1)
                    .children((
                        togli,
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

        Border::new()
            .background(ThemeBrush::SolidBackground)
            .padding(Thickness::uniform(14.0))
            .content(
                Grid::new()
                    .rows([
                        GridLength::Auto,
                        GridLength::Auto,
                        GridLength::STAR,
                        GridLength::Auto,
                    ])
                    .row_spacing(8.0)
                    .children((
                        in_alto,
                        StackPanel::new().grid_row(1).children((errore,)),
                        ScrollViewer::new().grid_row(2).content(elenco),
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
    if let Err(e) = App::run_component::<Pescatore>(()) {
        eprintln!("Impossibile aprire la finestra: {e}");
    }
}
