//! "Sempre in primo piano": su GNOME lo dà gratis il gestore delle finestre,
//! su Windows la finestra va messa "in cima a tutte" a mano.

use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumThreadWindows, GetClassNameW, GetClientRect, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SetWindowPos,
};
use windows::core::BOOL;

/// La larghezza dentro la finestra, in pixel indipendenti dalla scala. Sul thread della finestra.
pub fn larghezza() -> Option<f64> {
    unsafe extern "system" fn una(h: HWND, trovata: LPARAM) -> BOOL {
        let mut classe = [0u16; 64];
        let n = unsafe { GetClassNameW(h, &mut classe) } as usize;
        let mut r = RECT::default();
        if String::from_utf16_lossy(&classe[..n]) == "WinUIDesktopWin32WindowClass"
            && unsafe { GetClientRect(h, &mut r) }.is_ok()
        {
            let scala = f64::from(unsafe { GetDpiForWindow(h) }.max(96)) / 96.0;
            unsafe { *(trovata.0 as *mut Option<f64>) = Some(f64::from(r.right) / scala) };
            return false.into();
        }
        true.into()
    }
    let mut trovata: Option<f64> = None;
    unsafe {
        let _ = EnumThreadWindows(
            GetCurrentThreadId(),
            Some(una),
            LPARAM(&mut trovata as *mut _ as isize),
        );
    }
    trovata
}

/// Da chiamare sul thread della finestra, quando esiste.
pub fn imposta(si: bool) {
    unsafe {
        let _ = EnumThreadWindows(
            GetCurrentThreadId(),
            Some(una_finestra),
            LPARAM(si as isize),
        );
    }
}

unsafe extern "system" fn una_finestra(finestra: HWND, si: LPARAM) -> BOOL {
    let mut classe = [0u16; 64];
    let n = unsafe { GetClassNameW(finestra, &mut classe) } as usize;
    // La finestra di Rustabile: le altre del thread (e le altre app) non si toccano.
    if String::from_utf16_lossy(&classe[..n]) == "WinUIDesktopWin32WindowClass" {
        let posto = if si.0 != 0 {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        let _ = unsafe {
            SetWindowPos(
                finestra,
                Some(posto),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
        };
    }
    true.into()
}
