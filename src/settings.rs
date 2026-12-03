// The settings window: a page list on the left (Bar, Dock, Tray, General)
// and the page's settings on the right. Like Windows 11 Settings, every
// change applies at once; there is no Save button.
//
// Changes go through the same path as the right-click menus: config.ini is
// saved (Config::update, temp file then rename) and every bar and the dock
// are told to reload it. The window only exists while it's open: closing it
// destroys it and its drawing objects, so betterUI goes back to its usual
// memory use.
//
// `betterui.exe --settings` asks the copy already running to open it, with a
// registered window message that carries no data.

use std::cell::RefCell;
use std::sync::OnceLock;

use windows::core::{w, Result, HSTRING};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, POINT, RECT, TRUE, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DOWN, VK_END, VK_HOME, VK_NEXT,
    VK_PRIOR, VK_UP,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DestroyWindow, FindWindowW, GetClientRect, GetCursorPos,
    GetWindowThreadProcessId, IsIconic, PostMessageW, RegisterWindowMessageW, SetForegroundWindow, SetWindowPos,
    ShowWindow, CW_USEDEFAULT, HWND_TOP, MINMAXINFO, SWP_NOACTIVATE, SWP_NOZORDER, SW_RESTORE, SW_SHOWNORMAL,
    WINDOW_EX_STYLE, WM_APP, WM_CAPTURECHANGED, WM_CLOSE, WM_DPICHANGED, WM_DWMCOLORIZATIONCOLORCHANGED,
    WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT,
    WM_SETTINGCHANGE, WM_SIZE, WS_OVERLAPPEDWINDOW,
};

use crate::config::{Config, DockMode};
use crate::log;
use crate::shell::dock;
use crate::ui::controls::{self, Item, Look, Scroll, SliderPlace};
use crate::ui::render::{Color, Gfx, ICON_FONT, TEXT_FONT};
use crate::ui::{self, window, R, DIM, FG};

const CLASS: windows::core::PCWSTR = w!("betterUI.Settings");
/// config.ini changed (from a right-click menu or this window): reload it.
const WM_CONFIG_CHANGED: u32 = WM_APP + 0x40;
const WM_MOUSELEAVE: u32 = 0x02A3;

// ---- Look (logical pixels) -------------------------------------------------
const WIDTH: f32 = 960.0;
const HEIGHT: f32 = 680.0;
const MIN_WIDTH: f32 = 640.0;
const MIN_HEIGHT: f32 = 420.0;
const NAV_W: f32 = 260.0;
const CONTENT_MAX_W: f32 = 860.0;
const CARD_H: f32 = 68.0;
const OPTION_H: f32 = 44.0;
const GAP: f32 = 4.0;
const SLIDER_W: f32 = 200.0;
/// Windows 11 Settings' dark background, and its cards.
const BG: Color = Color(0.125, 0.125, 0.125, 1.0);
const CARD: Color = Color(1.0, 1.0, 1.0, 0.05);
const CARD_HOVER: Color = Color(1.0, 1.0, 1.0, 0.075);
const DISABLED_TEXT: Color = Color(1.0, 1.0, 1.0, 0.36);
const BG_COLORREF: u32 = 0x0020_2020;

// Segoe Fluent Icons
const ICON_BAR: &str = "\u{E7F4}"; // a monitor
const ICON_DOCK: &str = "\u{E71D}"; // an app grid
const ICON_TRAY: &str = "\u{E70D}"; // the bar's tray button
const ICON_GENERAL: &str = "\u{E713}"; // a gear

const OPACITY_STEP: u32 = 5;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Bar,
    Dock,
    Tray,
    General,
}

const PAGES: [Page; 4] = [Page::Bar, Page::Dock, Page::Tray, Page::General];

impl Page {
    fn title(self) -> &'static str {
        match self {
            Page::Bar => "Bar",
            Page::Dock => "Dock",
            Page::Tray => "Tray",
            Page::General => "General",
        }
    }
    fn icon(self) -> &'static str {
        match self {
            Page::Bar => ICON_BAR,
            Page::Dock => ICON_DOCK,
            Page::Tray => ICON_TRAY,
            Page::General => ICON_GENERAL,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Switch {
    Blur,
    Dock,
    DockStart,
    Tray,
    Autostart,
}

/// Something on the page the mouse can press.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Page(Page),
    Switch(Switch),
    BarMode(DockMode),
    DockMode(DockMode),
    Opacity,
    OpenLogFolder,
    Thumb,
}

enum Drag {
    Opacity(SliderPlace),
    /// Mouse y and scroll offset when the thumb was grabbed.
    Thumb(f32, f32),
}

struct Fonts {
    title: IDWriteTextFormat,
    text: IDWriteTextFormat,
    small: IDWriteTextFormat,
    bold: IDWriteTextFormat,
    icon: IDWriteTextFormat,
}

fn make_fonts(gfx: &Gfx, s: f32) -> Result<Fonts> {
    Ok(Fonts {
        title: gfx.text_format(TEXT_FONT, 28.0 * s, 600)?,
        text: gfx.text_format(TEXT_FONT, 14.0 * s, 400)?,
        small: gfx.text_format(TEXT_FONT, 12.0 * s, 400)?,
        bold: gfx.text_format(TEXT_FONT, 14.0 * s, 600)?,
        icon: gfx.text_format(ICON_FONT, 16.0 * s, 400)?,
    })
}

struct Settings {
    hwnd: HWND,
    gfx: Gfx,
    fonts: Fonts,
    dpi: u32,
    width: i32,
    height: i32,
    config: Config,
    autostart: bool,
    accent: Color,
    page: Page,
    scroll: Scroll,
    /// Where things were last drawn, for the mouse.
    hits: Vec<(R, Hit)>,
    slider: SliderPlace,
    thumb: Option<R>,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    drag: Option<Drag>,
    tracking_leave: bool,
}

thread_local! {
    static SETTINGS: RefCell<Option<Settings>> = const { RefCell::new(None) };
}

/// The message `--settings` sends to the running copy's bar.
pub fn show_message() -> u32 {
    static MSG: OnceLock<u32> = OnceLock::new();
    *MSG.get_or_init(|| unsafe { RegisterWindowMessageW(w!("betterUI.ShowSettings")) })
}

/// `betterui.exe --settings` while betterUI already runs: ask that copy to
/// open its settings window. Waits a little for its bar, in case it is
/// still starting (it waits for Explorer's taskbar first).
pub fn ask_running_copy() {
    let msg = show_message();
    for _ in 0..50 {
        if let Ok(bar) = unsafe { FindWindowW(w!("betterUI.TopBar"), None) } {
            if !bar.is_invalid() {
                unsafe {
                    // Let it bring its window to the front: we're the
                    // program the user just started, so we may pass that on.
                    let mut pid = 0u32;
                    GetWindowThreadProcessId(bar, Some(&mut pid));
                    if pid != 0 {
                        let _ = AllowSetForegroundWindow(pid);
                    }
                    let _ = PostMessageW(bar, msg, WPARAM(0), LPARAM(0));
                }
                return;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

/// Open the settings window, or bring it to the front if it's open.
pub fn open() {
    let existing = SETTINGS.with(|c| c.try_borrow().ok().and_then(|s| s.as_ref().map(|s| s.hwnd)));
    if let Some(hwnd) = existing {
        unsafe {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
        }
        return;
    }
    if let Err(e) = create() {
        log::write(&format!("settings window could not open: {e:?}"));
    }
}

/// Close it (betterUI is quitting).
pub fn close() {
    let taken = SETTINGS.with(|c| c.try_borrow_mut().ok().and_then(|mut s| s.take()));
    if let Some(s) = taken {
        unsafe {
            let _ = DestroyWindow(s.hwnd);
        }
    }
}

/// config.ini changed: the open window shows the new values.
pub fn config_changed() {
    let hwnd = SETTINGS.with(|c| c.try_borrow().ok().and_then(|s| s.as_ref().map(|s| s.hwnd)));
    if let Some(hwnd) = hwnd {
        unsafe {
            let _ = PostMessageW(hwnd, WM_CONFIG_CHANGED, WPARAM(0), LPARAM(0));
        }
    }
}

fn create() -> Result<()> {
    window::register_class(CLASS, Some(wndproc))?;
    // Open on the monitor with the mouse, centred in its work area.
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    let mon = window::monitor_info(unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTOPRIMARY) }).unwrap_or_default();
    let dpi = if mon.dpi == 0 { 96 } else { mon.dpi };
    let s = dpi as f32 / 96.0;
    let work = mon.work;
    let (ww, wh) = (work.right - work.left, work.bottom - work.top);
    let w = ((WIDTH * s) as i32).min(ww * 9 / 10).max(1);
    let h = ((HEIGHT * s) as i32).min(wh * 9 / 10).max(1);
    let (x, y) = if ww > 0 { (work.left + (ww - w) / 2, work.top + (wh - h) / 2) } else { (CW_USEDEFAULT, CW_USEDEFAULT) };

    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            w!("betterUI Settings"),
            WS_OVERLAPPEDWINDOW,
            x,
            y,
            w,
            h,
            None,
            None,
            GetModuleHandleW(None)?,
            None,
        )?
    };
    unsafe {
        let dark: BOOL = TRUE;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const _, 4);
        // Title bar the same colour as the window (Windows 11 only; ignored before).
        let caption = BG_COLORREF;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, &caption as *const _ as *const _, 4);
    }

    let gfx = Gfx::new_opaque()?;
    let fonts = make_fonts(&gfx, s)?;
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    let settings = Settings {
        hwnd,
        gfx,
        fonts,
        dpi,
        width: rc.right - rc.left,
        height: rc.bottom - rc.top,
        config: Config::load(),
        autostart: crate::autostart::is_enabled(),
        accent: ui::accent(),
        page: Page::Bar,
        scroll: Scroll::default(),
        hits: Vec::new(),
        slider: SliderPlace::default(),
        thumb: None,
        hover: None,
        pressed: None,
        drag: None,
        tracking_leave: false,
    };
    SETTINGS.with(|c| *c.borrow_mut() = Some(settings));
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);
    }
    log::write("settings window opened");
    Ok(())
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_CLOSE {
        // Take the state out before destroying: DestroyWindow sends
        // messages, which must not find it borrowed.
        let taken = SETTINGS.with(|c| match c.try_borrow_mut() {
            Ok(mut s) => s.take().map(Some),
            Err(_) => None,
        });
        match taken {
            Some(_) => {
                let _ = DestroyWindow(hwnd);
                log::write("settings window closed");
            }
            // Busy (a message sent while handling another): try again shortly.
            None => {
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        return LRESULT(0);
    }
    window::dispatch(&SETTINGS, hwnd, msg, wp, lp, Settings::handle)
}

impl Settings {
    fn scale(&self) -> f32 {
        self.dpi as f32 / 96.0
    }

    fn handle(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_PAINT => {
                let hwnd = self.hwnd;
                window::paint(hwnd, "settings", || self.paint());
                Some(LRESULT(0))
            }
            WM_SIZE => {
                self.width = (lp.0 & 0xFFFF) as i32;
                self.height = ((lp.0 >> 16) & 0xFFFF) as i32;
                self.gfx.resize(self.width.max(1) as u32, self.height.max(1) as u32);
                self.scroll.view = self.height as f32;
                self.scroll.to(self.scroll.offset);
                window::invalidate(self.hwnd);
                None
            }
            WM_GETMINMAXINFO => {
                let info = unsafe { &mut *(lp.0 as *mut MINMAXINFO) };
                let s = self.scale();
                info.ptMinTrackSize = POINT { x: (MIN_WIDTH * s) as i32, y: (MIN_HEIGHT * s) as i32 };
                Some(LRESULT(0))
            }
            WM_DPICHANGED => {
                self.dpi = ((wp.0 & 0xFFFF) as u32).max(96);
                if let Ok(f) = make_fonts(&self.gfx, self.scale()) {
                    self.fonts = f;
                }
                let r = unsafe { &*(lp.0 as *const RECT) };
                unsafe {
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND_TOP,
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                window::invalidate(self.hwnd);
                Some(LRESULT(0))
            }
            WM_CONFIG_CHANGED => {
                if let Some(c) = Config::load_checked() {
                    self.config = c;
                }
                self.autostart = crate::autostart::is_enabled();
                window::invalidate(self.hwnd);
                Some(LRESULT(0))
            }
            WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED => {
                self.accent = ui::accent();
                window::invalidate(self.hwnd);
                None
            }
            WM_MOUSEMOVE => {
                let (x, y) = window::client_point(lp);
                self.mouse_move(x, y);
                Some(LRESULT(0))
            }
            WM_MOUSELEAVE => {
                self.tracking_leave = false;
                if self.drag.is_none() {
                    self.set_hover(None);
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN => {
                let (x, y) = window::client_point(lp);
                self.press(x, y);
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                let (x, y) = window::client_point(lp);
                self.release(x, y);
                Some(LRESULT(0))
            }
            WM_CAPTURECHANGED => {
                self.drag = None;
                Some(LRESULT(0))
            }
            WM_MOUSEWHEEL => {
                let notches = window::wheel_notches(wp);
                self.scroll_by(-notches * 64.0 * self.scale());
                Some(LRESULT(0))
            }
            WM_KEYDOWN => {
                let s = self.scale();
                let page = self.height as f32 * 0.85;
                let key = wp.0 as u16;
                let moved = match key {
                    k if k == VK_DOWN.0 => self.scroll_by(40.0 * s),
                    k if k == VK_UP.0 => self.scroll_by(-40.0 * s),
                    k if k == VK_NEXT.0 => self.scroll_by(page),
                    k if k == VK_PRIOR.0 => self.scroll_by(-page),
                    k if k == VK_HOME.0 => self.scroll_by(-f32::MAX / 2.0),
                    k if k == VK_END.0 => self.scroll_by(f32::MAX / 2.0),
                    _ => false,
                };
                moved.then_some(LRESULT(0))
            }
            _ => None,
        }
    }

    fn scroll_by(&mut self, delta: f32) -> bool {
        let moved = self.scroll.by(delta);
        if moved {
            window::invalidate(self.hwnd);
        }
        moved
    }

    fn hit_at(&self, x: f32, y: f32) -> Option<Hit> {
        if self.thumb.map(|t| R::new(t.x - 4.0 * self.scale(), t.y, t.w + 8.0 * self.scale(), t.h).contains(x, y)) == Some(true) {
            return Some(Hit::Thumb);
        }
        self.hits.iter().rev().find(|(r, _)| r.contains(x, y)).map(|(_, h)| *h)
    }

    fn set_hover(&mut self, hit: Option<Hit>) {
        if hit != self.hover {
            self.hover = hit;
            window::invalidate(self.hwnd);
        }
    }

    fn mouse_move(&mut self, x: f32, y: f32) {
        if !self.tracking_leave {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut tme);
            }
            self.tracking_leave = true;
        }
        match self.drag {
            Some(Drag::Opacity(place)) => self.set_opacity(place.value_at(x)),
            Some(Drag::Thumb(start_y, start_offset)) => {
                if let Some(t) = self.thumb {
                    let (_, track_h) = self.thumb_track();
                    if self.scroll.drag_thumb(start_offset, y - start_y, track_h, t.h) {
                        window::invalidate(self.hwnd);
                    }
                }
            }
            None => {
                let hit = self.hit_at(x, y);
                self.set_hover(hit);
            }
        }
    }

    fn press(&mut self, x: f32, y: f32) {
        let hit = self.hit_at(x, y);
        self.pressed = hit;
        match hit {
            Some(Hit::Opacity) => {
                self.drag = Some(Drag::Opacity(self.slider));
                unsafe {
                    SetCapture(self.hwnd);
                }
                self.set_opacity(self.slider.value_at(x));
            }
            Some(Hit::Thumb) => {
                self.drag = Some(Drag::Thumb(y, self.scroll.offset));
                unsafe {
                    SetCapture(self.hwnd);
                }
                window::invalidate(self.hwnd);
            }
            _ => {}
        }
    }

    fn release(&mut self, x: f32, y: f32) {
        if self.drag.take().is_some() {
            unsafe {
                let _ = ReleaseCapture();
            }
            self.pressed = None;
            let hit = self.hit_at(x, y);
            self.hover = hit;
            window::invalidate(self.hwnd);
            return;
        }
        let pressed = self.pressed.take();
        let hit = self.hit_at(x, y);
        if pressed.is_some() && pressed == hit {
            if let Some(h) = hit {
                self.act(h);
            }
        }
    }

    /// Save a change and tell every bar, the dock and this window.
    fn apply(&mut self, change: impl FnOnce(&mut Config)) {
        Config::update(change);
        if let Some(c) = Config::load_checked() {
            self.config = c;
        }
        crate::shell::bar::notify_config_changed();
        window::invalidate(self.hwnd);
    }

    fn set_opacity(&mut self, value: f32) {
        let pct = ((value * 100.0 / OPACITY_STEP as f32).round() as u32 * OPACITY_STEP).min(100);
        if pct != self.config.bar_opacity {
            self.apply(|c| c.bar_opacity = pct);
        }
    }

    fn act(&mut self, hit: Hit) {
        match hit {
            Hit::Page(p) => {
                if p != self.page {
                    self.page = p;
                    self.scroll.offset = 0.0;
                    window::invalidate(self.hwnd);
                }
            }
            Hit::Switch(Switch::Blur) => {
                let on = !self.config.bar_blur;
                self.apply(|c| c.bar_blur = on);
            }
            Hit::Switch(Switch::Dock) => {
                let on = !self.config.dock_enabled;
                self.apply(|c| c.dock_enabled = on);
                // Saved first: creating the dock reads the setting.
                if self.config.dock_enabled {
                    dock::create();
                } else {
                    dock::destroy();
                }
            }
            Hit::Switch(Switch::DockStart) => {
                let on = !self.config.dock_start;
                self.apply(|c| c.dock_start = on);
            }
            Hit::Switch(Switch::Tray) => {
                let on = !self.config.tray_enabled;
                self.apply(|c| c.tray_enabled = on);
                if self.config.tray_enabled {
                    crate::shell::tray::start(crate::flyouts::tray::changed);
                } else {
                    crate::flyouts::tray::hide();
                    crate::shell::tray::stop();
                }
            }
            Hit::Switch(Switch::Autostart) => {
                let on = !self.autostart;
                crate::autostart::set_enabled(on);
                self.autostart = crate::autostart::is_enabled();
                window::invalidate(self.hwnd);
            }
            Hit::BarMode(m) => {
                if m != self.config.bar_mode {
                    self.apply(|c| c.bar_mode = m);
                }
            }
            Hit::DockMode(m) => {
                if m != self.config.dock_mode {
                    self.apply(|c| c.dock_mode = m);
                }
            }
            Hit::OpenLogFolder => unsafe {
                let dir = crate::storage::data_dir();
                ShellExecuteW(None, w!("open"), &HSTRING::from(dir.as_os_str()), None, None, SW_SHOWNORMAL);
            },
            Hit::Opacity | Hit::Thumb => {}
        }
    }

    /// The scrollbar's track: (top, height).
    fn thumb_track(&self) -> (f32, f32) {
        let s = self.scale();
        (4.0 * s, (self.height as f32 - 8.0 * s).max(1.0))
    }

    fn paint(&mut self) -> Result<()> {
        if self.width <= 0 || self.height <= 0 {
            return Ok(());
        }
        let items = self.layout()?;
        let frame = self.gfx.begin(self.hwnd, self.width as u32, self.height as u32)?;
        controls::draw(&frame, &items);
        self.gfx.end(frame)
    }

    fn look(&self, hit: Hit, enabled: bool) -> Look {
        Look { accent: self.accent, hovered: enabled && self.hover == Some(hit), enabled }
    }

    /// Lay out the whole window as a list of shapes and text, and note where
    /// everything clickable is.
    fn layout(&mut self) -> Result<Vec<Item>> {
        let s = self.scale();
        let (w, h) = (self.width as f32, self.height as f32);
        let mut items = Vec::new();
        let mut hits = Vec::new();
        items.push(Item::Rect(R::new(0.0, 0.0, w, h), 0.0, BG));

        // Page list.
        let nav_w = (NAV_W * s).min(w * 0.4);
        let mut y = 12.0 * s;
        for page in PAGES {
            let r = R::new(8.0 * s, y, nav_w - 16.0 * s, 38.0 * s);
            let icon = self.gfx.text(page.icon(), &self.fonts.icon, r.h)?;
            let label = self.gfx.text_fit(page.title(), &self.fonts.text, r.w - 52.0 * s, r.h)?;
            let hit = Hit::Page(page);
            controls::list_item(&mut items, r, icon, label, s, page == self.page, self.look(hit, true));
            hits.push((r, hit));
            y += r.h + 4.0 * s;
        }

        // The page, scrolled.
        let cx = nav_w + 16.0 * s;
        let cw = (w - cx - 28.0 * s).min(CONTENT_MAX_W * s).max(100.0 * s);
        let top = -self.scroll.offset;
        let title = self.gfx.text(self.page.title(), &self.fonts.title, 48.0 * s)?;
        items.push(Item::Text(title, cx, top + 16.0 * s, FG));
        let mut page = PageLayout { s, x: cx, w: cw, y: top + 80.0 * s, items: &mut items, hits: &mut hits };
        match self.page {
            Page::Bar => self.bar_page(&mut page)?,
            Page::Dock => self.dock_page(&mut page)?,
            Page::Tray => self.tray_page(&mut page)?,
            Page::General => self.general_page(&mut page)?,
        }
        let content = page.y - top + 24.0 * s;
        self.scroll.content = content;
        self.scroll.view = h;
        self.scroll.to(self.scroll.offset);

        // Scrollbar.
        let (ty, th) = self.thumb_track();
        self.thumb = self.scroll.thumb(w - 10.0 * s, ty, th, s);
        if let Some(t) = self.thumb {
            let active = self.hover == Some(Hit::Thumb) || matches!(self.drag, Some(Drag::Thumb(..)));
            controls::scrollbar(&mut items, t, s, active);
        }
        self.hits = hits;
        Ok(items)
    }

    fn bar_page(&mut self, p: &mut PageLayout) -> Result<()> {
        let s = p.s;
        let opacity = self.config.bar_opacity;
        let card = p.card(&self.gfx, &self.fonts, "Opacity", "How solid the bar looks. The dock and dropdowns follow it.", 300.0 * s, self.look(Hit::Opacity, true))?;
        let right = card.x + card.w - 20.0 * s;
        let slider_x = right - SLIDER_W * s;
        let look = self.look(Hit::Opacity, true);
        self.slider = controls::slider(p.items, slider_x, card.y + card.h / 2.0, SLIDER_W * s, s, opacity as f32 / 100.0, look);
        p.hits.push((self.slider.hit, Hit::Opacity));
        let pct = self.gfx.text(&format!("{opacity}%"), &self.fonts.text, card.h)?;
        let px = slider_x - 20.0 * s - pct.width;
        p.items.push(Item::Text(pct, px, card.y, DIM));

        self.switch_card(p, "Blur behind the bar", "Acrylic glass: blurs the windows behind the bar and the dock.", Switch::Blur, self.config.bar_blur, true)?;

        p.section(&self.gfx, &self.fonts, "Visibility")?;
        let mode = self.config.bar_mode;
        let options = [
            (DockMode::Always, "Always show", "Keeps a strip at the top of the screen, so windows never go under it"),
            (DockMode::AutoHide, "Auto-hide", "Shows when the mouse touches the top edge"),
            (DockMode::Smart, "Hide when a window covers it", "Shows again when the mouse touches the top edge"),
        ];
        for (m, label, desc) in options {
            self.choice(p, label, desc, Hit::BarMode(m), m == mode, true)?;
        }
        Ok(())
    }

    fn dock_page(&mut self, p: &mut PageLayout) -> Result<()> {
        let on = self.config.dock_enabled;
        self.switch_card(p, "Show the dock", "Pinned and running apps at the bottom of the screen.", Switch::Dock, on, true)?;
        self.switch_card(p, "Start button", "A Start button at the left end of the dock.", Switch::DockStart, self.config.dock_start, on)?;
        p.section(&self.gfx, &self.fonts, "Visibility")?;
        let mode = self.config.dock_mode;
        let options = [
            (DockMode::Smart, "Hide when a window covers it", "Shows again when the mouse touches the bottom edge"),
            (DockMode::AutoHide, "Auto-hide", "Shows when the mouse touches the bottom edge"),
            (DockMode::Always, "Always show", "Stays over windows"),
        ];
        for (m, label, desc) in options {
            self.choice(p, label, desc, Hit::DockMode(m), m == mode, on)?;
        }
        Ok(())
    }

    fn tray_page(&mut self, p: &mut PageLayout) -> Result<()> {
        self.switch_card(
            p,
            "Tray icons on the bar",
            "A dropdown on the bar with your apps' tray icons. Windows keeps its own copy either way.",
            Switch::Tray,
            self.config.tray_enabled,
            true,
        )
    }

    fn general_page(&mut self, p: &mut PageLayout) -> Result<()> {
        let s = p.s;
        self.switch_card(p, "Start with Windows", "Start betterUI when you sign in.", Switch::Autostart, self.autostart, true)?;

        let card = p.card(&self.gfx, &self.fonts, "Log and settings files", "The folder with log.txt and config.ini.", 140.0 * s, self.look(Hit::OpenLogFolder, true))?;
        let label = self.gfx.text("Open folder", &self.fonts.text, 32.0 * s)?;
        let bw = label.width + 32.0 * s;
        let br = R::new(card.x + card.w - 20.0 * s - bw, card.y + (card.h - 32.0 * s) / 2.0, bw, 32.0 * s);
        controls::button(p.items, br, label, s, self.look(Hit::OpenLogFolder, true));
        p.hits.push((card, Hit::OpenLogFolder));

        let version = format!("betterUI {}", env!("CARGO_PKG_VERSION"));
        p.card(&self.gfx, &self.fonts, &version, "Free software under the GPL-3.0 licence.", 0.0, Look { accent: self.accent, hovered: false, enabled: true })?;
        Ok(())
    }

    /// A card with a title, a description and an on/off switch; the whole
    /// card toggles it.
    fn switch_card(&mut self, p: &mut PageLayout, title: &str, desc: &str, which: Switch, on: bool, enabled: bool) -> Result<()> {
        let s = p.s;
        let hit = Hit::Switch(which);
        let card = p.card(&self.gfx, &self.fonts, title, desc, 100.0 * s, self.look(hit, enabled))?;
        let (sw, sh) = controls::switch_size(s);
        let sx = card.x + card.w - 20.0 * s - sw;
        controls::switch(p.items, sx, card.y + (card.h - sh) / 2.0, s, on, self.look(hit, enabled));
        let state = self.gfx.text(if on { "On" } else { "Off" }, &self.fonts.text, card.h)?;
        let color = if enabled { FG } else { DISABLED_TEXT };
        let tx = sx - 12.0 * s - state.width;
        p.items.push(Item::Text(state, tx, card.y, color));
        if enabled {
            p.hits.push((card, hit));
        }
        Ok(())
    }

    /// One choice of several: a round button, a label and a description.
    fn choice(&mut self, p: &mut PageLayout, label: &str, desc: &str, hit: Hit, selected: bool, enabled: bool) -> Result<()> {
        let s = p.s;
        let r = R::new(p.x, p.y, p.w, OPTION_H * s + 12.0 * s);
        let hovered = enabled && self.hover == Some(hit);
        p.items.push(Item::Rect(r, 4.0 * s, if hovered { CARD_HOVER } else { CARD }));
        controls::radio(p.items, r.x + 30.0 * s, r.y + r.h / 2.0, s, selected, self.look(hit, enabled));
        let tx = r.x + 56.0 * s;
        let tw = (r.w - 76.0 * s).max(1.0);
        let (fg, dim) = if enabled { (FG, DIM) } else { (DISABLED_TEXT, DISABLED_TEXT) };
        let t = self.gfx.text_fit(label, &self.fonts.text, tw, 20.0 * s)?;
        p.items.push(Item::Text(t, tx, r.y + 9.0 * s, fg));
        let d = self.gfx.text_fit(desc, &self.fonts.small, tw, 18.0 * s)?;
        p.items.push(Item::Text(d, tx, r.y + 29.0 * s, dim));
        if enabled {
            p.hits.push((r, hit));
        }
        p.y += r.h + GAP * s;
        Ok(())
    }
}

/// Where the next card goes on a page, and the lists it adds to.
struct PageLayout<'a> {
    s: f32,
    x: f32,
    w: f32,
    y: f32,
    items: &'a mut Vec<Item>,
    hits: &'a mut Vec<(R, Hit)>,
}

impl PageLayout<'_> {
    /// A card with a title and a description; the control is added by the
    /// caller at its right end, in the `control_w` kept free for it.
    fn card(&mut self, gfx: &Gfx, fonts: &Fonts, title: &str, desc: &str, control_w: f32, look: Look) -> Result<R> {
        let (hovered, enabled) = (look.hovered, look.enabled);
        let s = self.s;
        let r = R::new(self.x, self.y, self.w, CARD_H * s);
        self.items.push(Item::Rect(r, 4.0 * s, if hovered { CARD_HOVER } else { CARD }));
        let tx = r.x + 20.0 * s;
        let tw = (r.w - 40.0 * s - control_w - 24.0 * s).max(80.0 * s);
        let (fg, dim) = if enabled { (FG, DIM) } else { (DISABLED_TEXT, DISABLED_TEXT) };
        let t = gfx.text_fit(title, &fonts.text, tw, 20.0 * s)?;
        self.items.push(Item::Text(t, tx, r.y + 13.0 * s, fg));
        let d = gfx.text_fit(desc, &fonts.small, tw, 18.0 * s)?;
        self.items.push(Item::Text(d, tx, r.y + 35.0 * s, dim));
        self.y += r.h + GAP * s;
        Ok(r)
    }

    /// A heading above a group of cards.
    fn section(&mut self, gfx: &Gfx, fonts: &Fonts, title: &str) -> Result<()> {
        let s = self.s;
        self.y += 20.0 * s;
        let t = gfx.text(title, &fonts.bold, 28.0 * s)?;
        self.items.push(Item::Text(t, self.x + 2.0 * s, self.y, FG));
        self.y += 32.0 * s;
        Ok(())
    }
}
