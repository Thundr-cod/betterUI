// The settings flyout, opened from *Settings…* on the bar's or the dock's
// right-click menu, or with `betterui.exe --settings`. Tabs across the top
// (Bar, Dock, Tray, General) and that tab's settings underneath, scrolling
// if they don't fit. Every change applies at once; there is no Save button.
//
// Changes go through the same path as the right-click menus: config.ini is
// saved (Config::update, temp file then rename) and every bar and the dock
// are told to reload it.
//
// `betterui.exe --settings` asks the copy already running to open it, with a
// registered window message that carries no data.

use std::cell::RefCell;
use std::ops::RangeInclusive;
use std::sync::OnceLock;

use windows::core::{w, Result, HSTRING};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, PostMessageW, RegisterWindowMessageW,
    SW_SHOWNORMAL, WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_PAINT,
};

use super::popup::{self, Popup};
use crate::config::{Config, DockMode, BAR_HEIGHTS, DEFAULT_BAR_HEIGHT, DEFAULT_DOCK_ICON_SIZE, DOCK_ICON_SIZES};
use crate::log;
use crate::shell::dock;
use crate::ui::controls::{self, Item, Look, Scroll, SliderPlace};
use crate::ui::render::{Color, Gfx, TEXT_FONT};
use crate::ui::{self, window, R, DIM, FAINT, FG, HOVER};

/// config.ini changed (from a right-click menu or this flyout): reload it.
const WM_CONFIG_CHANGED: u32 = WM_APP + 0x40;
const WM_MOUSELEAVE: u32 = 0x02A3;

// ---- Look (logical pixels) -------------------------------------------------
const WIDTH: f32 = 380.0;
const PAD: f32 = 14.0;
const TAB_H: f32 = 32.0;
const ROW_H: f32 = 52.0;
const CHOICE_H: f32 = 38.0;
const GAP: f32 = 4.0;
/// Never taller than this (it scrolls instead), nor than the screen.
const MAX_HEIGHT: f32 = 560.0;
const ROW_HOVER: Color = Color(1.0, 1.0, 1.0, 0.10);
const DISABLED_TEXT: Color = Color(1.0, 1.0, 1.0, 0.36);
const OPACITY_STEP: u32 = 5;
/// Sizes move in whole steps of this many pixels.
const SIZE_STEP: u32 = 2;

/// A setting changed with a slider.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Level {
    Opacity,
    BarHeight,
    DockIconSize,
}

impl Level {
    /// The values it can take and the step between them.
    fn range(self) -> (RangeInclusive<u32>, u32) {
        match self {
            Level::Opacity => (0..=100, OPACITY_STEP),
            Level::BarHeight => (BAR_HEIGHTS, SIZE_STEP),
            Level::DockIconSize => (DOCK_ICON_SIZES, SIZE_STEP),
        }
    }

    fn get(self, c: &Config) -> u32 {
        match self {
            Level::Opacity => c.bar_opacity,
            Level::BarHeight => c.bar_height,
            Level::DockIconSize => c.dock_icon_size,
        }
    }

    fn set(self, c: &mut Config, v: u32) {
        match self {
            Level::Opacity => c.bar_opacity = v,
            Level::BarHeight => c.bar_height = v,
            Level::DockIconSize => c.dock_icon_size = v,
        }
    }

    /// Where `v` sits along the slider, 0..1.
    fn fraction(self, v: u32) -> f32 {
        let (range, _) = self.range();
        let (lo, hi) = (*range.start() as f32, *range.end() as f32);
        ((v as f32 - lo) / (hi - lo)).clamp(0.0, 1.0)
    }

    /// The value at `fraction` along the slider, on a whole step.
    fn value_at(self, fraction: f32) -> u32 {
        let (range, step) = self.range();
        let (lo, hi) = (*range.start(), *range.end());
        let v = lo as f32 + fraction.clamp(0.0, 1.0) * (hi - lo) as f32;
        let stepped = lo + ((v - lo as f32) / step as f32).round() as u32 * step;
        stepped.clamp(lo, hi)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
    Bar,
    Dock,
    Tray,
    General,
}

const TABS: [(Tab, &str); 4] = [(Tab::Bar, "Bar"), (Tab::Dock, "Dock"), (Tab::Tray, "Tray"), (Tab::General, "General")];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Switch {
    Blur,
    Dock,
    DockStart,
    Tray,
    Autostart,
}

/// Something in the flyout the mouse can press.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Tab(Tab),
    Switch(Switch),
    BarMode(DockMode),
    DockMode(DockMode),
    Slider(Level),
    OpenLogFolder,
    Thumb,
}

enum Drag {
    Slider(Level, SliderPlace),
    /// Mouse y and scroll offset when the thumb was grabbed.
    Thumb(f32, f32),
}

/// Where the flyout opens: under the bar, or above the dock.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum From {
    Bar,
    Dock,
}

struct Fonts {
    text: IDWriteTextFormat,
    bold: IDWriteTextFormat,
    small: IDWriteTextFormat,
}

fn make_fonts(gfx: &Gfx, s: f32) -> Result<Fonts> {
    Ok(Fonts {
        text: gfx.text_format(TEXT_FONT, 13.0 * s, 400)?,
        bold: gfx.text_format(TEXT_FONT, 13.0 * s, 600)?,
        small: gfx.text_format(TEXT_FONT, 12.0 * s, 400)?,
    })
}

struct Flyout {
    popup: Popup,
    fonts: Fonts,
    config: Config,
    autostart: bool,
    accent: Color,
    tab: Tab,
    /// Where it was opened, to re-place it when its height changes.
    anchor: RECT,
    from: From,
    scroll: Scroll,
    /// Where things were last drawn, for the mouse.
    hits: Vec<(R, Hit)>,
    /// The sliders on the current tab, where they were last drawn.
    sliders: Vec<(Level, SliderPlace)>,
    thumb: Option<R>,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    drag: Option<Drag>,
    tracking_leave: bool,
}

thread_local! {
    static FLYOUT: RefCell<Option<Flyout>> = const { RefCell::new(None) };
}

/// The message `--settings` sends to the running copy's bar.
pub fn show_message() -> u32 {
    static MSG: OnceLock<u32> = OnceLock::new();
    *MSG.get_or_init(|| unsafe { RegisterWindowMessageW(w!("betterUI.ShowSettings")) })
}

/// `betterui.exe --settings` while betterUI already runs: ask that copy to
/// open its settings. Waits a little for its bar, in case it is still
/// starting (it waits for Explorer's taskbar first).
pub fn ask_running_copy() {
    let msg = show_message();
    for _ in 0..50 {
        if let Ok(bar) = unsafe { FindWindowW(w!("betterUI.TopBar"), None) } {
            if !bar.is_invalid() {
                unsafe {
                    // Let it bring its flyout to the front: we're the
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

/// Open the flyout at `anchor` (a screen rectangle: the bar's right end, or
/// the dock where it was right-clicked).
pub fn open(anchor: RECT, from: From) {
    if let Err(e) = ensure_created() {
        log::write(&format!("settings flyout could not be created: {e:?}"));
        return;
    }
    window::with_state(&FLYOUT, |f| f.show(anchor, from));
}

/// config.ini changed: an open flyout shows the new values.
pub fn config_changed() {
    let hwnd = FLYOUT.with(|c| c.try_borrow().ok().and_then(|f| f.as_ref().map(|f| f.popup.hwnd)));
    if let Some(hwnd) = hwnd {
        unsafe {
            let _ = PostMessageW(hwnd, WM_CONFIG_CHANGED, WPARAM(0), LPARAM(0));
        }
    }
}

/// The bar's bottom edge (`from` Bar) or the dock's top edge (`from` Dock)
/// on `monitor` moved to `edge`, because its size setting changed: an open
/// flyout that opened from it moves along, so it keeps touching it.
pub fn edge_moved(from: From, monitor: RECT, edge: i32) {
    window::with_state(&FLYOUT, |f| {
        let inside = |r: &RECT| r.left >= monitor.left && r.left < monitor.right && r.top >= monitor.top && r.top < monitor.bottom;
        if f.from != from || !f.popup.visible() || !inside(&f.anchor) {
            return;
        }
        match from {
            From::Bar => f.anchor.bottom = edge,
            From::Dock => {
                f.anchor.top = edge;
                f.anchor.bottom = edge;
            }
        }
        f.place();
    });
}

fn ensure_created() -> Result<()> {
    if FLYOUT.with(|c| c.borrow().is_some()) {
        return Ok(());
    }
    let popup = Popup::new(w!("betterUI.SettingsFlyout"), w!("betterUI settings"), Some(wndproc), None)?;
    let fonts = make_fonts(&popup.gfx, 1.0)?;
    let flyout = Flyout {
        popup,
        fonts,
        config: Config::load(),
        autostart: false,
        accent: ui::accent(),
        tab: Tab::Bar,
        anchor: RECT::default(),
        from: From::Bar,
        scroll: Scroll::default(),
        hits: Vec::new(),
        sliders: Vec::new(),
        thumb: None,
        hover: None,
        pressed: None,
        drag: None,
        tracking_leave: false,
    };
    FLYOUT.with(|c| *c.borrow_mut() = Some(flyout));
    Ok(())
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    window::dispatch(&FLYOUT, hwnd, msg, wp, lp, Flyout::handle)
}

impl Flyout {
    fn scale(&self) -> f32 {
        self.popup.scale()
    }

    fn show(&mut self, anchor: RECT, from: From) {
        let (_, dpi_changed) = self.popup.locate(&anchor);
        if dpi_changed {
            match make_fonts(&self.popup.gfx, self.scale()) {
                Ok(f) => self.fonts = f,
                Err(e) => log::write(&format!("flyout fonts failed: {e:?}")),
            }
        }
        if let Some(c) = Config::load_checked() {
            self.config = c;
        }
        self.autostart = crate::autostart::is_enabled();
        self.accent = ui::accent();
        self.popup.set_opacity(self.config.bar_opacity);
        self.anchor = anchor;
        self.from = from;
        self.scroll.offset = 0.0;
        self.hover = None;
        self.place();
    }

    /// Size the flyout to its content (at most MAX_HEIGHT and the screen)
    /// and put it in place.
    fn place(&mut self) {
        let (work, _) = self.popup.locate(&self.anchor);
        let s = self.scale();
        let content = self.layout().map(|(_, h)| h).unwrap_or(200.0 * s);
        let room = (work.bottom - work.top) as f32 - 60.0 * s;
        let h = content.min(MAX_HEIGHT * s).min(room.max(200.0 * s)).ceil() as i32;
        self.scroll.view = h as f32;
        self.scroll.to(self.scroll.offset);
        let w = (WIDTH * s).round() as i32;
        match self.from {
            From::Bar => self.popup.show(&self.anchor, &work, w, h),
            From::Dock => self.popup.show_above(&self.anchor, &work, w, h),
        }
    }

    fn hide(&mut self) {
        self.release_drag();
        self.popup.hide();
    }

    fn handle(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_PAINT => {
                let hwnd = self.popup.hwnd;
                window::paint(hwnd, "settings flyout", || self.paint());
                Some(LRESULT(0))
            }
            m if popup::wants_close(m, wp) => {
                self.hide();
                if m == WM_ACTIVATE { None } else { Some(LRESULT(0)) }
            }
            WM_CONFIG_CHANGED => {
                if let Some(c) = Config::load_checked() {
                    self.config = c;
                }
                self.popup.set_opacity(self.config.bar_opacity);
                self.popup.invalidate();
                Some(LRESULT(0))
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
                if self.scroll.by(-window::wheel_notches(wp) * 48.0 * self.scale()) {
                    self.popup.invalidate();
                }
                Some(LRESULT(0))
            }
            _ => None,
        }
    }

    fn hit_at(&self, x: f32, y: f32) -> Option<Hit> {
        let s = self.scale();
        if self.thumb.map(|t| R::new(t.x - 4.0 * s, t.y, t.w + 8.0 * s, t.h).contains(x, y)) == Some(true) {
            return Some(Hit::Thumb);
        }
        self.hits.iter().rev().find(|(r, _)| r.contains(x, y)).map(|(_, h)| *h)
    }

    fn set_hover(&mut self, hit: Option<Hit>) {
        if hit != self.hover {
            self.hover = hit;
            self.popup.invalidate();
        }
    }

    fn mouse_move(&mut self, x: f32, y: f32) {
        if !self.tracking_leave {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.popup.hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut tme);
            }
            self.tracking_leave = true;
        }
        match self.drag {
            Some(Drag::Slider(level, place)) => self.set_level(level, place.value_at(x)),
            Some(Drag::Thumb(start_y, start_offset)) => {
                if let Some(t) = self.thumb {
                    let (_, track_h) = self.thumb_track();
                    if self.scroll.drag_thumb(start_offset, y - start_y, track_h, t.h) {
                        self.popup.invalidate();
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
            Some(Hit::Slider(level)) => {
                let Some(&(_, place)) = self.sliders.iter().find(|(l, _)| *l == level) else { return };
                self.drag = Some(Drag::Slider(level, place));
                unsafe {
                    SetCapture(self.popup.hwnd);
                }
                self.set_level(level, place.value_at(x));
            }
            Some(Hit::Thumb) => {
                self.drag = Some(Drag::Thumb(y, self.scroll.offset));
                unsafe {
                    SetCapture(self.popup.hwnd);
                }
                self.popup.invalidate();
            }
            _ => {}
        }
    }

    fn release_drag(&mut self) -> bool {
        if self.drag.take().is_some() {
            unsafe {
                let _ = ReleaseCapture();
            }
            return true;
        }
        false
    }

    fn release(&mut self, x: f32, y: f32) {
        if self.release_drag() {
            self.pressed = None;
            self.hover = self.hit_at(x, y);
            self.popup.invalidate();
            return;
        }
        let pressed = self.pressed.take();
        let hit = self.hit_at(x, y);
        if let Some(h) = hit.filter(|h| pressed == Some(*h)) {
            self.act(h);
        }
    }

    /// Save a change and tell every bar, the dock and this flyout.
    fn apply(&mut self, change: impl FnOnce(&mut Config)) {
        Config::update(change);
        if let Some(c) = Config::load_checked() {
            self.config = c;
        }
        crate::shell::bar::notify_config_changed();
        self.popup.invalidate();
    }

    /// A slider moved to `fraction` (0..1) of its track.
    fn set_level(&mut self, level: Level, fraction: f32) {
        let v = level.value_at(fraction);
        if v != level.get(&self.config) {
            self.apply(|c| level.set(c, v));
            if level == Level::Opacity {
                self.popup.set_opacity(v);
            }
        }
    }

    fn act(&mut self, hit: Hit) {
        match hit {
            Hit::Tab(t) => {
                if t != self.tab {
                    self.tab = t;
                    self.scroll.offset = 0.0;
                    // Each tab has its own height.
                    self.place();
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
                    crate::shell::tray::start(super::tray::changed);
                } else {
                    super::tray::hide();
                    crate::shell::tray::stop();
                }
            }
            Hit::Switch(Switch::Autostart) => {
                crate::autostart::set_enabled(!self.autostart);
                self.autostart = crate::autostart::is_enabled();
                self.popup.invalidate();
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
            Hit::OpenLogFolder => {
                // Explorer comes to the front, so the flyout closes.
                let dir = crate::storage::data_dir();
                unsafe {
                    ShellExecuteW(None, w!("open"), &HSTRING::from(dir.as_os_str()), None, None, SW_SHOWNORMAL);
                }
            }
            Hit::Slider(_) | Hit::Thumb => {}
        }
    }

    /// The scrollbar's track: (top, height), below the tabs.
    fn thumb_track(&self) -> (f32, f32) {
        let s = self.scale();
        let top = PAD * s + TAB_H * s + 8.0 * s;
        (top, (self.popup.height as f32 - top - 6.0 * s).max(1.0))
    }

    fn paint(&mut self) -> Result<()> {
        let (items, _) = self.layout()?;
        self.popup.paint_items(&items)
    }

    fn look(&self, hit: Hit, enabled: bool) -> Look {
        Look { accent: self.accent, hovered: enabled && self.hover == Some(hit), enabled }
    }

    /// Lay out the flyout as a list of shapes and text, note where
    /// everything clickable is, and return the full content height (used
    /// both to size the window and to paint it, so the two agree).
    fn layout(&mut self) -> Result<(Vec<Item>, f32)> {
        let s = self.scale();
        let w = WIDTH * s;
        let pad = PAD * s;
        let inner = w - 2.0 * pad;
        let mut items: Vec<Item> = Vec::new();
        let mut hits: Vec<(R, Hit)> = Vec::new();

        // The tab's settings, scrolled, under the tabs. Laid out first so
        // the tabs are painted over anything scrolled up beneath them.
        let body_top = pad + TAB_H * s + 12.0 * s;
        let mut body_items = Vec::new();
        self.sliders.clear();
        let mut body = Body { s, x: pad, w: inner, y: body_top - self.scroll.offset, items: &mut body_items, hits: &mut hits };
        match self.tab {
            Tab::Bar => self.bar_tab(&mut body)?,
            Tab::Dock => self.dock_tab(&mut body)?,
            Tab::Tray => self.tray_tab(&mut body)?,
            Tab::General => self.general_tab(&mut body)?,
        }
        let content = body.y + self.scroll.offset + pad - GAP * s;
        self.scroll.content = content;
        self.scroll.view = self.popup.height as f32;
        if self.popup.height > 0 {
            self.scroll.to(self.scroll.offset);
        }
        // Rows scrolled up under the tabs are cut off there, and can't be clicked there.
        let clip_top = body_top - 6.0 * s;
        items.push(Item::Clip(R::new(0.0, clip_top, w, 100_000.0)));
        items.extend(body_items);
        items.push(Item::Unclip);
        hits.retain(|(r, _)| r.y + r.h > clip_top);

        // Tabs.
        let tab_h = TAB_H * s;
        items.push(Item::Rect(R::new(pad, pad, inner, tab_h), 8.0 * s, FAINT));
        let tab_w = inner / TABS.len() as f32;
        for (i, (tab, label)) in TABS.iter().enumerate() {
            let r = R::new(pad + tab_w * i as f32, pad, tab_w, tab_h);
            let active = self.tab == *tab;
            if active {
                items.push(Item::Rect(R::new(r.x + 3.0 * s, r.y + 3.0 * s, r.w - 6.0 * s, r.h - 6.0 * s), 6.0 * s, HOVER));
            } else if self.hover == Some(Hit::Tab(*tab)) {
                items.push(Item::Rect(R::new(r.x + 3.0 * s, r.y + 3.0 * s, r.w - 6.0 * s, r.h - 6.0 * s), 6.0 * s, FAINT));
            }
            let t = self.popup.gfx.text_fit(label, &self.fonts.bold, r.w - 8.0 * s, tab_h)?;
            let x = r.x + (r.w - t.width) / 2.0;
            items.push(Item::Text(t, x, pad, if active { FG } else { DIM }));
            hits.push((r, Hit::Tab(*tab)));
        }

        // Scrollbar, when the tab is taller than the flyout.
        let (ty, th) = self.thumb_track();
        self.thumb = if self.popup.height > 0 { self.scroll.thumb(w - 9.0 * s, ty, th, s) } else { None };
        if let Some(t) = self.thumb {
            let active = self.hover == Some(Hit::Thumb) || matches!(self.drag, Some(Drag::Thumb(..)));
            controls::scrollbar(&mut items, t, s, active);
        }
        self.hits = hits;
        Ok((items, content))
    }

    fn bar_tab(&mut self, b: &mut Body) -> Result<()> {
        self.slider_row(b, "Opacity", Level::Opacity, true)?;
        self.slider_row(b, "Height", Level::BarHeight, true)?;
        self.switch_row(b, "Blur behind the bar", "Also the dock and these dropdowns", Switch::Blur, self.config.bar_blur, true)?;

        b.heading(&self.popup.gfx, &self.fonts, "Show the bar")?;
        let mode = self.config.bar_mode;
        for (m, label) in [
            (DockMode::Always, "Always (keeps its strip of the screen)"),
            (DockMode::AutoHide, "Auto-hide (shows at the top edge)"),
            (DockMode::Smart, "Hide when a window covers it"),
        ] {
            self.choice(b, label, Hit::BarMode(m), m == mode, true)?;
        }
        Ok(())
    }

    fn dock_tab(&mut self, b: &mut Body) -> Result<()> {
        let on = self.config.dock_enabled;
        self.switch_row(b, "Show the dock", "Pinned and running apps", Switch::Dock, on, true)?;
        self.switch_row(b, "Start button", "At the left end of the dock", Switch::DockStart, self.config.dock_start, on)?;
        self.slider_row(b, "Icon size", Level::DockIconSize, on)?;
        b.heading(&self.popup.gfx, &self.fonts, "Show the dock")?;
        let mode = self.config.dock_mode;
        for (m, label) in [
            (DockMode::Smart, "Hide when a window covers it"),
            (DockMode::AutoHide, "Auto-hide (shows at the bottom edge)"),
            (DockMode::Always, "Always"),
        ] {
            self.choice(b, label, Hit::DockMode(m), m == mode, on)?;
        }
        Ok(())
    }

    fn tray_tab(&mut self, b: &mut Body) -> Result<()> {
        self.switch_row(b, "Tray icons on the bar", "Windows keeps its own copy either way", Switch::Tray, self.config.tray_enabled, true)
    }

    fn general_tab(&mut self, b: &mut Body) -> Result<()> {
        let s = b.s;
        self.switch_row(b, "Start with Windows", "When you sign in", Switch::Autostart, self.autostart, true)?;

        let hit = Hit::OpenLogFolder;
        let r = b.row(&self.popup.gfx, &self.fonts, "Log and settings files", "log.txt and config.ini", self.look(hit, true), 110.0 * s)?;
        let label = self.popup.gfx.text("Open folder", &self.fonts.text, 28.0 * s)?;
        let bw = label.width + 24.0 * s;
        let br = R::new(r.x + r.w - 12.0 * s - bw, r.y + (r.h - 28.0 * s) / 2.0, bw, 28.0 * s);
        controls::button(b.items, br, label, s, self.look(hit, true));
        b.hits.push((r, hit));

        let version = format!("betterUI {}  \u{00B7}  GPL-3.0", env!("CARGO_PKG_VERSION"));
        let t = self.popup.gfx.text(&version, &self.fonts.small, 28.0 * s)?;
        let logo = (18.0 * s).round();
        controls::logo(b.items, b.x + 12.0 * s, b.y + 2.0 * s + (28.0 * s - logo) / 2.0, logo);
        b.items.push(Item::Text(t, b.x + 12.0 * s + logo + 8.0 * s, b.y + 2.0 * s, DIM));
        b.y += 32.0 * s;
        Ok(())
    }

    /// A row with a title, a description and an on/off switch; the whole
    /// row toggles it.
    fn switch_row(&mut self, b: &mut Body, title: &str, desc: &str, which: Switch, on: bool, enabled: bool) -> Result<()> {
        let s = b.s;
        let hit = Hit::Switch(which);
        let look = self.look(hit, enabled);
        let r = b.row(&self.popup.gfx, &self.fonts, title, desc, look, 90.0 * s)?;
        let (sw, sh) = controls::switch_size(s);
        let sx = r.x + r.w - 12.0 * s - sw;
        controls::switch(b.items, sx, r.y + (r.h - sh) / 2.0, s, on, look);
        let state = self.popup.gfx.text(if on { "On" } else { "Off" }, &self.fonts.text, r.h)?;
        let tx = sx - 8.0 * s - state.width;
        b.items.push(Item::Text(state, tx, r.y, if enabled { DIM } else { DISABLED_TEXT }));
        if enabled {
            b.hits.push((r, hit));
        }
        Ok(())
    }

    /// A row with a label and the value on top, and a slider across it.
    fn slider_row(&mut self, b: &mut Body, label: &str, level: Level, enabled: bool) -> Result<()> {
        let s = b.s;
        let v = level.get(&self.config);
        let hit = Hit::Slider(level);
        let r = R::new(b.x, b.y, b.w, 64.0 * s);
        let dragged = matches!(self.drag, Some(Drag::Slider(l, _)) if l == level);
        let look = Look { hovered: enabled && (self.hover == Some(hit) || dragged), ..self.look(hit, enabled) };
        b.items.push(Item::Rect(r, 6.0 * s, if look.hovered { ROW_HOVER } else { FAINT }));
        let (fg, dim) = if enabled { (FG, DIM) } else { (DISABLED_TEXT, DISABLED_TEXT) };
        let label = self.popup.gfx.text(label, &self.fonts.text, 28.0 * s)?;
        b.items.push(Item::Text(label, r.x + 12.0 * s, r.y + 4.0 * s, fg));
        let value = match level {
            Level::Opacity => format!("{v}%"),
            Level::BarHeight if v == DEFAULT_BAR_HEIGHT => format!("{v} px (default)"),
            Level::DockIconSize if v == DEFAULT_DOCK_ICON_SIZE => format!("{v} px (default)"),
            _ => format!("{v} px"),
        };
        let value = self.popup.gfx.text(&value, &self.fonts.text, 28.0 * s)?;
        let vx = r.x + r.w - 12.0 * s - value.width;
        b.items.push(Item::Text(value, vx, r.y + 4.0 * s, dim));
        let place = controls::slider(b.items, r.x + 22.0 * s, r.y + 44.0 * s, r.w - 44.0 * s, s, level.fraction(v), look);
        if enabled {
            self.sliders.push((level, place));
            b.hits.push((place.hit, hit));
        }
        b.y += r.h + GAP * s;
        Ok(())
    }

    /// One choice of several: a round button and a label.
    fn choice(&mut self, b: &mut Body, label: &str, hit: Hit, selected: bool, enabled: bool) -> Result<()> {
        let s = b.s;
        let r = R::new(b.x, b.y, b.w, CHOICE_H * s);
        let look = self.look(hit, enabled);
        b.items.push(Item::Rect(r, 6.0 * s, if look.hovered { ROW_HOVER } else { FAINT }));
        controls::radio(b.items, r.x + 22.0 * s, r.y + r.h / 2.0, s, selected, look);
        let t = self.popup.gfx.text_fit(label, &self.fonts.text, r.w - 56.0 * s, r.h)?;
        b.items.push(Item::Text(t, r.x + 44.0 * s, r.y, if enabled { FG } else { DISABLED_TEXT }));
        if enabled {
            b.hits.push((r, hit));
        }
        b.y += r.h + GAP * s;
        Ok(())
    }
}

/// Where the next row goes, and the lists it adds to.
struct Body<'a> {
    s: f32,
    x: f32,
    w: f32,
    y: f32,
    items: &'a mut Vec<Item>,
    hits: &'a mut Vec<(R, Hit)>,
}

impl Body<'_> {
    /// A row with a title and a description; the caller adds the control
    /// at its right end, in the `control_w` kept free for it.
    fn row(&mut self, gfx: &Gfx, fonts: &Fonts, title: &str, desc: &str, look: Look, control_w: f32) -> Result<R> {
        let s = self.s;
        let r = R::new(self.x, self.y, self.w, ROW_H * s);
        self.items.push(Item::Rect(r, 6.0 * s, if look.hovered { ROW_HOVER } else { FAINT }));
        let tw = (r.w - 24.0 * s - control_w).max(60.0 * s);
        let (fg, dim) = if look.enabled { (FG, DIM) } else { (DISABLED_TEXT, DISABLED_TEXT) };
        let t = gfx.text_fit(title, &fonts.text, tw, 20.0 * s)?;
        self.items.push(Item::Text(t, r.x + 12.0 * s, r.y + 8.0 * s, fg));
        let d = gfx.text_fit(desc, &fonts.small, tw, 18.0 * s)?;
        self.items.push(Item::Text(d, r.x + 12.0 * s, r.y + 27.0 * s, dim));
        self.y += r.h + GAP * s;
        Ok(r)
    }

    /// A small heading above a group of rows.
    fn heading(&mut self, gfx: &Gfx, fonts: &Fonts, title: &str) -> Result<()> {
        let s = self.s;
        self.y += 8.0 * s;
        let t = gfx.text(title, &fonts.bold, 24.0 * s)?;
        self.items.push(Item::Text(t, self.x + 2.0 * s, self.y, DIM));
        self.y += 28.0 * s;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sliders_land_on_whole_steps_in_range() {
        assert_eq!(Level::Opacity.value_at(0.0), 0);
        assert_eq!(Level::Opacity.value_at(0.62), 60);
        assert_eq!(Level::Opacity.value_at(1.0), 100);
        for level in [Level::BarHeight, Level::DockIconSize] {
            let (range, step) = level.range();
            assert_eq!(level.value_at(-1.0), *range.start());
            assert_eq!(level.value_at(2.0), *range.end());
            for i in 0..=100 {
                let v = level.value_at(i as f32 / 100.0);
                assert!(range.contains(&v) && (v - range.start()) % step == 0, "{level:?} {v}");
            }
        }
        // The defaults are reachable, and a value maps back to itself.
        for (level, v) in [(Level::BarHeight, DEFAULT_BAR_HEIGHT), (Level::DockIconSize, DEFAULT_DOCK_ICON_SIZE)] {
            assert_eq!(level.value_at(level.fraction(v)), v);
        }
    }
}
