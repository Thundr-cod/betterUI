// Registering the bar as a Windows "app bar" so Windows reserves screen space
// for it: maximized windows stop below the bar instead of going under it.

use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::UI::Shell::{SHAppBarMessage, APPBARDATA};

// Constants from shellapi.h (declared here so their types are exact).
pub const ABM_NEW: u32 = 0x0;
pub const ABM_REMOVE: u32 = 0x1;
pub const ABM_QUERYPOS: u32 = 0x2;
pub const ABM_SETPOS: u32 = 0x3;
pub const ABM_GETSTATE: u32 = 0x4;
pub const ABM_ACTIVATE: u32 = 0x6;
pub const ABM_WINDOWPOSCHANGED: u32 = 0x9;
pub const ABM_SETSTATE: u32 = 0xA;

pub const ABN_POSCHANGED: usize = 0x1;
pub const ABN_FULLSCREENAPP: usize = 0x2;

pub const ABE_TOP: u32 = 1;
pub const ABS_AUTOHIDE: u32 = 0x1;

fn data(hwnd: HWND) -> APPBARDATA {
    APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: hwnd,
        ..Default::default()
    }
}

pub fn register(hwnd: HWND, callback_msg: u32) {
    let mut abd = data(hwnd);
    abd.uCallbackMessage = callback_msg;
    let ok = unsafe { SHAppBarMessage(ABM_NEW, &mut abd) };
    note(|| format!("appbar: register -> {ok} (0 = already registered)"));
}

pub fn unregister(hwnd: HWND) {
    let mut abd = data(hwnd);
    let ok = unsafe { SHAppBarMessage(ABM_REMOVE, &mut abd) };
    note(|| format!("appbar: unregister -> {ok}"));
}

/// Reserve a strip `height` pixels tall at the top of `monitor`.
/// Returns the rectangle the bar window should occupy.
pub fn reserve_top(hwnd: HWND, monitor: RECT, height: i32) -> RECT {
    let mut abd = data(hwnd);
    abd.uEdge = ABE_TOP;
    abd.rc = RECT {
        left: monitor.left,
        top: monitor.top,
        right: monitor.right,
        bottom: monitor.top + height,
    };
    let asked = abd.rc;
    unsafe {
        let query = SHAppBarMessage(ABM_QUERYPOS, &mut abd);
        let offered = abd.rc;
        abd.rc.bottom = abd.rc.top + height;
        let set = SHAppBarMessage(ABM_SETPOS, &mut abd);
        note(|| format!("appbar: asked {} -> offered {} (query {query}), set {} (set {set})", show(&asked), show(&offered), show(&abd.rc)));
    }
    abd.rc
}

/// Make `top` the top of the work area `work` (the part of a monitor that
/// maximized windows fill), keeping its other edges. While its taskbar is
/// hidden, Explorer accepts an app bar's position (ABM_SETPOS returns 1)
/// but doesn't change the work area, so the bar does it itself. Windows
/// then fits maximized windows to the new area. Returns whether it worked.
pub fn set_work_top(work: RECT, top: i32) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPIF_SENDCHANGE, SPI_SETWORKAREA,
    };
    let mut area = RECT { top, ..work };
    let ok = unsafe { SystemParametersInfoW(SPI_SETWORKAREA, 0, Some(&mut area as *mut RECT as *mut _), SPIF_SENDCHANGE) };
    if let Err(e) = &ok {
        crate::log::write(&format!("could not set the work area to {}: {e:?}", show(&area)));
    }
    ok.is_ok()
}

pub fn activated(hwnd: HWND) {
    let mut abd = data(hwnd);
    abd.lParam = LPARAM(0);
    unsafe {
        SHAppBarMessage(ABM_ACTIVATE, &mut abd);
    }
}

pub fn moved(hwnd: HWND) {
    let mut abd = data(hwnd);
    unsafe {
        SHAppBarMessage(ABM_WINDOWPOSCHANGED, &mut abd);
    }
}

// ---- Diagnostics ------------------------------------------------------------
// Logs what Windows answers for the next few app bar calls, to find why the
// bar's reserved strip is sometimes not kept after switching bar visibility.

use std::sync::atomic::{AtomicU32, Ordering};

static LOG_CALLS: AtomicU32 = AtomicU32::new(0);

/// Log the next `calls` app bar calls.
pub fn log_next(calls: u32) {
    LOG_CALLS.store(calls, Ordering::Relaxed);
}

/// Are app bar calls being logged right now?
pub fn logging() -> bool {
    LOG_CALLS.load(Ordering::Relaxed) > 0
}

fn note(line: impl FnOnce() -> String) {
    let left = LOG_CALLS.load(Ordering::Relaxed);
    if left > 0 {
        LOG_CALLS.store(left - 1, Ordering::Relaxed);
        crate::log::write(&line());
    }
}

pub fn show(r: &RECT) -> String {
    format!("({},{})-({},{})", r.left, r.top, r.right, r.bottom)
}
