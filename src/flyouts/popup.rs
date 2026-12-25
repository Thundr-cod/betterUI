// What every flyout window has in common: a dark, blurred, rounded popup
// that opens under a bar button, follows that monitor's DPI, closes when the
// user clicks elsewhere or presses Esc, and optionally refreshes on a timer
// while open.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::DWMWCP_ROUND;
use windows::Win32::Graphics::Gdi::{MonitorFromRect, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::{
    IsWindowVisible, KillTimer, SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow, HWND_TOPMOST,
    SWP_NOACTIVATE, SWP_NOMOVE, SW_HIDE, SW_SHOW, SW_SHOWNORMAL, WA_INACTIVE, WM_ACTIVATE, WM_KEYDOWN, WNDPROC,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};

use super::widgets::{self, Item};
use crate::ui::render::{Frame, Gfx};
use crate::ui::{backdrop, panel_bg, window};

pub struct Popup {
    pub hwnd: HWND,
    pub gfx: Gfx,
    pub dpi: u32,
    pub opacity: f32,
    pub width: i32,
    pub height: i32,
    /// Timer id and interval to run while open.
    refresh: Option<(usize, u32)>,
}

impl Popup {
    pub fn new(class: PCWSTR, title: PCWSTR, wndproc: WNDPROC, refresh: Option<(usize, u32)>) -> Result<Self> {
        window::register_class(class, wndproc)?;
        let hwnd = window::create(class, title, WS_EX_TOOLWINDOW | WS_EX_TOPMOST, 0, 0, 100, 100)?;
        window::style(hwnd, DWMWCP_ROUND);
        backdrop::set_blur(hwnd, true);
        Ok(Self { hwnd, gfx: Gfx::new()?, dpi: 96, opacity: 0.85, width: 0, height: 0, refresh })
    }

    pub fn scale(&self) -> f32 {
        self.dpi as f32 / 96.0
    }

    pub fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd).as_bool() }
    }

    /// Flyouts follow the bar's opacity, but never get too see-through to read.
    pub fn set_opacity(&mut self, bar_opacity: u32) {
        self.opacity = bar_opacity.max(70) as f32 / 100.0;
    }

    /// The work area of the monitor under `anchor`, and whether its DPI
    /// differs from last time (the caller then remakes its fonts).
    pub fn locate(&mut self, anchor: &RECT) -> (RECT, bool) {
        let m = window::monitor_info(unsafe { MonitorFromRect(anchor, MONITOR_DEFAULTTOPRIMARY) }).unwrap_or_default();
        let dpi = if m.dpi == 0 { 96 } else { m.dpi };
        let changed = dpi != self.dpi;
        self.dpi = dpi;
        (m.work, changed)
    }

    /// Open at size `w` x `h` under `anchor`, right-aligned to it and kept
    /// inside `work`.
    pub fn show(&mut self, anchor: &RECT, work: &RECT, w: i32, h: i32) {
        let (x, y) = place(anchor, work, w, (6.0 * self.scale()).round() as i32);
        self.show_at(x, y, w, h);
    }

    /// Open at size `w` x `h` above `anchor` (the dock), centred on it and
    /// kept inside `work`.
    pub fn show_above(&mut self, anchor: &RECT, work: &RECT, w: i32, h: i32) {
        let (x, y) = place_above(anchor, work, w, h, (6.0 * self.scale()).round() as i32);
        self.show_at(x, y, w, h);
    }

    fn show_at(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.width = w;
        self.height = h;
        // Something may have minimized it while closed; SW_SHOW would keep it so.
        window::unminimize(self.hwnd);
        unsafe {
            let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
            self.gfx.resize(w as u32, h as u32);
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.hwnd);
            if let Some((id, ms)) = self.refresh {
                SetTimer(self.hwnd, id, ms, None);
            }
        }
        self.invalidate();
    }

    pub fn hide(&mut self) {
        unsafe {
            if let Some((id, _)) = self.refresh {
                let _ = KillTimer(self.hwnd, id);
            }
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    /// Change size in place (the content grew or shrank).
    pub fn resize(&mut self, w: i32, h: i32) {
        if (w, h) == (self.width, self.height) {
            return;
        }
        self.width = w;
        self.height = h;
        unsafe {
            let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, w, h, SWP_NOACTIVATE | SWP_NOMOVE);
        }
        self.gfx.resize(w as u32, h as u32);
    }

    pub fn invalidate(&self) {
        window::invalidate(self.hwnd);
    }

    /// The window height for content laid out as `layout` (items and
    /// height), with a fallback if the layout failed.
    pub fn height_of(&self, layout: Result<(Vec<Item>, f32)>) -> i32 {
        match layout {
            Ok((_, h)) => h.ceil() as i32,
            Err(_) => (200.0 * self.scale()) as i32,
        }
    }

    /// Paint laid-out items on the flyout's background.
    pub fn paint_items(&mut self, items: &[Item]) -> Result<()> {
        let Some(frame) = self.begin() else { return Ok(()) };
        let frame = frame?;
        widgets::draw(&frame, items);
        self.gfx.end(frame)
    }

    /// Start a frame with the flyout's background drawn. None while the
    /// window has no size yet.
    pub fn begin(&mut self) -> Option<Result<Frame>> {
        if self.width <= 0 || self.height <= 0 {
            return None;
        }
        let frame = match self.gfx.begin(self.hwnd, self.width as u32, self.height as u32) {
            Ok(f) => f,
            Err(e) => return Some(Err(e)),
        };
        frame.round_rect(0.0, 0.0, self.width as f32, self.height as f32, 0.0, panel_bg(self.opacity));
        Some(Ok(frame))
    }
}

/// Did the user click elsewhere or press Esc? Then the flyout closes.
pub fn wants_close(msg: u32, wp: WPARAM) -> bool {
    match msg {
        WM_ACTIVATE => (wp.0 & 0xFFFF) as u32 == WA_INACTIVE,
        WM_KEYDOWN => wp.0 as u16 == VK_ESCAPE.0,
        _ => false,
    }
}

/// Top-left position for a `w`-wide flyout under `anchor`, right-aligned to
/// it and kept inside the work area.
pub fn place(anchor: &RECT, work: &RECT, w: i32, gap: i32) -> (i32, i32) {
    let x = (anchor.right - w).clamp(work.left + gap, (work.right - w - gap).max(work.left + gap));
    let y = work.top.max(anchor.bottom) + gap;
    (x, y)
}

/// Top-left position for a `w` x `h` flyout above `anchor`, centred on it
/// and kept inside the work area.
pub fn place_above(anchor: &RECT, work: &RECT, w: i32, h: i32, gap: i32) -> (i32, i32) {
    let centre = (anchor.left + anchor.right) / 2;
    let x = (centre - w / 2).clamp(work.left + gap, (work.right - w - gap).max(work.left + gap));
    let y = (anchor.top - h - gap).max(work.top + gap);
    (x, y)
}

/// How many things may be opening at once, and how many are.
const MAX_OPENING: usize = 8;
static OPENING: AtomicUsize = AtomicUsize::new(0);

/// Open a Settings page, a shortcut, an exe or a URI, e.g.
/// "ms-settings:bluetooth". An exe starts in its own folder, as from Explorer
/// (betterUI's own is System32 when it was started at sign-in); a shortcut
/// says itself where it starts.
pub fn open_uri(uri: &str) {
    let path = Path::new(uri);
    let is_exe = path.is_absolute() && path.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe"));
    let dir = path.parent().filter(|_| is_exe).map(|d| HSTRING::from(d.as_os_str()));
    let file = HSTRING::from(uri);
    if OPENING.fetch_add(1, Ordering::Relaxed) >= MAX_OPENING {
        OPENING.fetch_sub(1, Ordering::Relaxed);
        crate::log::write(&format!("not opening {}: {MAX_OPENING} others are still opening", crate::log::file_name(uri)));
        return;
    }
    // On its own thread: it can take long (a shortcut to a network drive that
    // is offline), and the bar and dock would stand still meanwhile.
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            // Finish before returning, since the thread ends right after.
            fMask: SEE_MASK_NOASYNC,
            lpVerb: w!("open"),
            lpFile: PCWSTR(file.as_ptr()),
            lpDirectory: dir.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        if let Err(e) = ShellExecuteExW(&mut info) {
            crate::log::write(&format!("could not open {}: {e}", crate::log::file_name(&file.to_string())));
        }
        OPENING.fetch_sub(1, Ordering::Relaxed);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flyout_wider_than_its_monitor_is_placed_not_a_crash() {
        // No room (and an empty work area, when the monitor lookup failed).
        for right in [0, 300] {
            let work = RECT { left: 0, top: 0, right, bottom: 800 };
            let anchor = RECT { left: 0, top: 0, right, bottom: 32 };
            assert_eq!(place(&anchor, &work, 380, 6), (6, 38));
            assert_eq!(place_above(&anchor, &work, 380, 200, 6).0, 6);
        }
    }

    #[test]
    fn only_so_many_things_open_at_once() {
        OPENING.store(MAX_OPENING, Ordering::Relaxed);
        open_uri("C:\\not started.exe");
        // Turned away and not counted. Had it started, there'd be one more.
        assert_eq!(OPENING.swap(0, Ordering::Relaxed), MAX_OPENING);
    }

    #[test]
    fn a_flyout_is_right_aligned_to_its_button() {
        let work = RECT { left: 0, top: 32, right: 1920, bottom: 1080 };
        let anchor = RECT { left: 1800, top: 0, right: 1850, bottom: 32 };
        assert_eq!(place(&anchor, &work, 380, 6), (1470, 38));
    }
}
