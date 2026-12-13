//! L'avviso «c'è un sito da pescare»: una piccola finestra color ruggine in basso a destra,
//! sopra le altre, quando Pescatore è nella barra di sistema e si copia l'indirizzo di un
//! sito supportato. È una seconda finestra della stessa app, creata all'avvio e nascosta.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumThreadWindows, GWL_EXSTYLE, GWL_STYLE, GetWindowLongPtrW, GetWindowTextW, HWND_TOPMOST,
    SPI_GETWORKAREA, SW_HIDE, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    SystemParametersInfoW, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW,
    WS_POPUP,
};
use windows::core::BOOL;
use windows_reactor::*;

pub const TITOLO: &str = "Avviso di Pescatore";
const LARGO: f64 = 400.0;
const ALTO: f64 = 128.0;
/// Dopo questo tempo l'avviso se ne va da solo; l'indirizzo resta nella barra di Pescatore.
const DURATA: Duration = Duration::from_secs(20);

const RUGGINE: Color = Color::argb(255, 208, 96, 42);
const FONDO: Color = Color::argb(255, 32, 26, 23);
const ICONA: &[u8] = include_bytes!("../pescatore-96.png");

/// Gli indirizzi da mostrare, messi da Pescatore.
static DA_MOSTRARE: Mutex<Option<String>> = Mutex::new(None);
/// La risposta dell'avviso, letta da Pescatore: gli indirizzi da pescare.
static DA_PESCARE: Mutex<Option<String>> = Mutex::new(None);

pub fn mostra(indirizzi: String) {
    *DA_MOSTRARE.lock().unwrap_or_else(|e| e.into_inner()) = Some(indirizzi);
}

pub fn da_pescare() -> Option<String> {
    DA_PESCARE.lock().unwrap_or_else(|e| e.into_inner()).take()
}

#[derive(Clone)]
pub enum Messaggio {
    Tick,
    Pesca,
    LasciaStare,
}

pub struct Avviso {
    indirizzi: Option<String>,
    dal: Instant,
    pronta: bool,
}

impl Avviso {
    fn tick(contesto: &ComponentContext<Self>) {
        contesto.spawn_background(|_| {
            std::thread::sleep(Duration::from_millis(250));
            Messaggio::Tick
        });
    }

    fn chiudi(&mut self) {
        self.indirizzi = None;
        if let Some(h) = finestra() {
            unsafe {
                let _ = ShowWindow(h, SW_HIDE);
            }
        }
    }
}

impl Component for Avviso {
    type Input = ();
    type Message = Messaggio;

    fn create(_: &(), contesto: &ComponentContext<Self>) -> Self {
        Self::tick(contesto);
        Avviso {
            indirizzi: None,
            dal: Instant::now(),
            pronta: false,
        }
    }

    fn update(&mut self, messaggio: Messaggio, contesto: &ComponentContext<Self>) {
        match messaggio {
            Messaggio::Tick => {
                Self::tick(contesto);
                if self.pronta && !crate::vassoio::principale_aperta() {
                    // Chiusa la finestra di Pescatore, l'app finisce anche se l'avviso c'è ancora.
                    std::process::exit(0);
                }
                if !self.pronta {
                    // Al primo giro: senza bordi né barra del titolo, fuori dalla barra delle
                    // applicazioni, e nascosta finché non serve.
                    if let Some(h) = finestra() {
                        prepara(h);
                        self.pronta = true;
                    }
                }
                if let Some(nuovi) = DA_MOSTRARE.lock().unwrap_or_else(|e| e.into_inner()).take() {
                    self.indirizzi = Some(nuovi);
                    self.dal = Instant::now();
                    if let Some(h) = finestra() {
                        appari(h);
                    }
                }
                if self.indirizzi.is_some() && self.dal.elapsed() > DURATA {
                    self.chiudi();
                }
            }
            Messaggio::Pesca => {
                *DA_PESCARE.lock().unwrap_or_else(|e| e.into_inner()) = self.indirizzi.take();
                self.chiudi();
            }
            Messaggio::LasciaStare => self.chiudi(),
        }
    }

    fn view(&self, _: &(), vista: &mut ViewContext<Self>) -> View {
        vista.window_title(TITOLO);
        vista.window_visuals(WindowVisuals::new().client_size(LARGO, ALTO));
        let indirizzi = self.indirizzi.clone().unwrap_or_default();
        let quanti = indirizzi.split_whitespace().count();
        let primo = indirizzi
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .to_string();
        let titolo = if quanti > 1 {
            format!("{quanti} siti da pescare")
        } else {
            "Un sito da pescare".into()
        };
        Border::new()
            .background(FONDO)
            .border_brush(RUGGINE)
            .border_thickness(Thickness::new(2.0, 2.0, 2.0, 2.0))
            .padding(Thickness::new(14.0, 12.0, 14.0, 12.0))
            .content(
                Grid::new()
                    .columns([GridLength::Auto, GridLength::STAR])
                    .rows([GridLength::STAR, GridLength::Auto])
                    .column_spacing(14.0)
                    .children((
                        Image::new()
                            .source_data(EncodedImage::new(ICONA.to_vec()))
                            .width(56.0)
                            .height(56.0)
                            .vertical_alignment(VerticalAlignment::Top),
                        StackPanel::new().grid_column(1).children((
                            TextBlock::new()
                                .text(titolo)
                                .font_size(16.0)
                                .font_weight(FontWeight::SEMI_BOLD)
                                .foreground(Color::argb(255, 251, 238, 228)),
                            TextBlock::new()
                                .text(primo)
                                .foreground(Color::argb(255, 240, 141, 79))
                                .text_trimming(TextTrimming::CharacterEllipsis)
                                .max_lines(1),
                        )),
                        StackPanel::new()
                            .grid_column(1)
                            .grid_row(1)
                            .orientation(Orientation::Horizontal)
                            .horizontal_alignment(HorizontalAlignment::Right)
                            .spacing(8.0)
                            .children((
                                Button::new()
                                    .on_click(vista.message(Messaggio::LasciaStare))
                                    .automation_name("Lascia stare")
                                    .content("Lascia stare"),
                                // Un pulsante color ruggine: WinUI non cambia lo sfondo dei Button.
                                Border::new()
                                    .background(RUGGINE)
                                    .corner_radius(CornerRadius::uniform(4.0))
                                    .padding(Thickness::new(18.0, 5.0, 18.0, 6.0))
                                    .automation_name("Pesca")
                                    .on_pointer_pressed(
                                        vista.callback(|_: PointerEventInfo| Messaggio::Pesca),
                                    )
                                    .content(
                                        TextBlock::new()
                                            .text("Pesca")
                                            .font_weight(FontWeight::SEMI_BOLD)
                                            .foreground(Color::argb(255, 255, 255, 255)),
                                    ),
                            )),
                    )),
            )
            .into()
    }
}

/// La finestra dell'avviso, riconosciuta dal titolo fra quelle del thread.
fn finestra() -> Option<HWND> {
    unsafe extern "system" fn guarda(h: HWND, trovata: LPARAM) -> BOOL {
        let mut testo = [0u16; 64];
        let n = unsafe { GetWindowTextW(h, &mut testo) } as usize;
        if String::from_utf16_lossy(&testo[..n]) == TITOLO {
            unsafe { *(trovata.0 as *mut Option<HWND>) = Some(h) };
            return false.into();
        }
        true.into()
    }
    let mut trovata = None;
    unsafe {
        let _ = EnumThreadWindows(
            GetCurrentThreadId(),
            Some(guarda),
            LPARAM(&mut trovata as *mut _ as isize),
        );
    }
    trovata
}

fn prepara(h: HWND) {
    unsafe {
        let _ = ShowWindow(h, SW_HIDE);
        let stile = GetWindowLongPtrW(h, GWL_STYLE);
        SetWindowLongPtrW(
            h,
            GWL_STYLE,
            (stile & !(WS_OVERLAPPEDWINDOW.0 as isize)) | WS_POPUP.0 as isize,
        );
        let esteso = GetWindowLongPtrW(h, GWL_EXSTYLE);
        SetWindowLongPtrW(
            h,
            GWL_EXSTYLE,
            (esteso & !(WS_EX_APPWINDOW.0 as isize))
                | (WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0) as isize,
        );
        let angoli = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            h,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &angoli as *const _ as *const _,
            size_of_val(&angoli) as u32,
        );
    }
}

/// In basso a destra, sopra la barra delle applicazioni, senza rubare la tastiera.
fn appari(h: HWND) {
    unsafe {
        let mut lavoro = RECT::default();
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut lavoro as *mut _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let scala = GetDpiForWindow(h) as f64 / 96.0;
        let scala = if scala > 0.0 { scala } else { 1.0 };
        let (w, a) = ((LARGO * scala) as i32, (ALTO * scala) as i32);
        let margine = (16.0 * scala) as i32;
        let _ = SetWindowPos(
            h,
            Some(HWND_TOPMOST),
            lavoro.right - w - margine,
            lavoro.bottom - a - margine,
            w,
            a,
            SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
    }
}
