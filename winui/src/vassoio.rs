//! L'icona nella barra di sistema: ridotta a icona, la finestra di Pescatore sparisce dalla
//! barra delle applicazioni e resta qui, continuando a scaricare e a guardare gli appunti.
//! Un clic sull'icona la riporta; il menu ha «Apri Pescatore» ed «Esci».

use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumThreadWindows, GetWindowTextW, IsIconic, IsWindowVisible, SW_HIDE, SW_RESTORE,
    SetForegroundWindow, ShowWindow,
};
use windows::core::BOOL;

pub struct Vassoio {
    _icona: TrayIcon,
    apri: MenuId,
    esci: MenuId,
}

/// Cosa chiede l'utente dall'icona.
pub enum Richiesta {
    Apri,
    Esci,
}

impl Vassoio {
    /// Sul thread della finestra, quando esiste. L'icona è la stessa dell'eseguibile.
    pub fn crea() -> Option<Self> {
        let apri = MenuItem::new("Apri Pescatore", true, None);
        let esci = MenuItem::new("Esci", true, None);
        let menu = Menu::new();
        menu.append_items(&[&apri, &esci]).ok()?;
        let icona = TrayIconBuilder::new()
            .with_tooltip("Pescatore")
            .with_icon(Icon::from_resource(1, None).ok()?)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .ok()?;
        Some(Vassoio {
            _icona: icona,
            apri: apri.id().clone(),
            esci: esci.id().clone(),
        })
    }

    /// Le richieste arrivate dall'ultimo giro.
    pub fn richiesta(&self) -> Option<Richiesta> {
        while let Ok(evento) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = evento
            {
                return Some(Richiesta::Apri);
            }
        }
        while let Ok(evento) = MenuEvent::receiver().try_recv() {
            if evento.id == self.apri {
                return Some(Richiesta::Apri);
            }
            if evento.id == self.esci {
                return Some(Richiesta::Esci);
            }
        }
        None
    }
}

/// La finestra principale: quella del thread il cui titolo comincia con «Pescatore»
/// (l'avviso si chiama diversamente).
fn principale() -> Option<HWND> {
    unsafe extern "system" fn guarda(h: HWND, trovata: LPARAM) -> BOOL {
        let mut testo = [0u16; 64];
        let n = unsafe { GetWindowTextW(h, &mut testo) } as usize;
        if String::from_utf16_lossy(&testo[..n]).starts_with("Pescatore") {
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

/// Ridotta a icona: la nasconde. Restituisce se adesso è nascosta.
pub fn nascondi_se_ridotta() -> bool {
    let Some(h) = principale() else { return false };
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_HIDE);
        }
        !IsWindowVisible(h).as_bool()
    }
}

pub fn mostra() {
    if let Some(h) = principale() {
        unsafe {
            let _ = ShowWindow(h, SW_RESTORE);
            let _ = SetForegroundWindow(h);
        }
    }
}

/// Esiste ancora la finestra principale? Quando la si chiude, l'app deve finire anche se
/// l'avviso (nascosto) è ancora aperto.
pub fn principale_aperta() -> bool {
    principale().is_some()
}
