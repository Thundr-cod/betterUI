// The dock: pinned and running apps at the bottom of the screen.
//
// Visibility (right-click the dock to change):
//   smart     shown while nothing overlaps it; hides when a window covers
//             its spot (e.g. a maximized window); comes back when the mouse
//             touches the bottom edge of the screen
//   autohide  hidden until the mouse touches the bottom edge
//   always    always shown
// It always stays hidden while a fullscreen app (game, video) is in front.
//
// Clicking an icon opens the app, focuses its window, or minimizes it if it
// is already in front. Middle-click opens a new window.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

use windows::core::{w, Result};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::Graphics::Dwm::DWMWCP_ROUND;
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, GetCursorPos, GetForegroundWindow, IsIconic, PostMessageW,
    SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow, ShowWindowAsync, HWND_TOPMOST, SW_MINIMIZE,
    SW_RESTORE, SW_SHOWNA, WM_APP, WM_CLOSE, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_DWMCOLORIZATIONCOLORCHANGED, WM_LBUTTONUP, WM_MBUTTONUP,
    WM_MOUSEACTIVATE, WM_PAINT, WM_RBUTTONUP, WM_TIMER, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};

use super::slide::Slide;
use crate::config::{Config, DockMode};
use crate::flyouts::popup::open_uri;
use crate::flyouts::settings;
use crate::log;
use crate::system::apps::{self, DockItem, Pin};
use crate::ui::icon_loader::{Loader, Pixels, Request, Source};
use crate::ui::icons::Icons;
use crate::ui::render::{Color, Frame, Gfx, TEXT_FONT};
use crate::ui::window::{self, Menu, MA_NOACTIVATE, WM_UNMINIMIZE};
use crate::ui::{self, backdrop, panel_bg, R, DIM, FAINT, FG};

const TIMER_POLL: usize = 1; // 100 ms: mouse, hover, visibility
const TIMER_ANIM: usize = 2; // ~60 fps while sliding in or out
const WM_ICON_READY: u32 = WM_APP + 0x31; // the icon loader finished one
const WM_CONFIG_CHANGED: u32 = WM_APP + 0x33; // the bar's look settings changed
const POLL_MS: u32 = 100;

// The dock's look at its design size (logical pixels); all of it is scaled
// to the `dock_icon_size` setting, which replaces ICON.
const ICON: f32 = 30.0;
const SLOT: f32 = 42.0;
const PAD: f32 = 6.0;
const SEP: f32 = 17.0; // room for the divider between pinned and other apps
const MARGIN: f32 = 8.0; // gap between dock and screen bottom
/// The line between pinned apps and other running apps.
const DIVIDER: Color = Color(1.0, 1.0, 1.0, 0.35);
/// The Start button's logo colour (the Windows 11 taskbar's blue).
const START_BLUE: Color = Color(0.0, 0.62, 1.0, 1.0);

const MENU_NEW: usize = 1;
const MENU_PIN: usize = 2;
const MENU_CLOSE: usize = 3;
const MENU_MODE_SMART: usize = 11;
const MENU_MODE_AUTOHIDE: usize = 12;
const MENU_MODE_ALWAYS: usize = 13;
const MENU_START_BUTTON: usize = 21;
const MENU_SETTINGS: usize = 31;

thread_local! {
    static DOCK: RefCell<Option<Dock>> = const { RefCell::new(None) };
}

struct Dock {
    hwnd: HWND,
    gfx: Gfx,
    letter_font: IDWriteTextFormat,
    icons: Option<Icons>,
    bitmaps: HashMap<String, Option<ID2D1Bitmap>>,
    /// When an icon lookup last came back empty, so it's retried later
    /// instead of never (a Store app's content attaches after its window
    /// opens, so the first lookup can miss).
    icon_misses: HashMap<String, Instant>,
    /// Loads icons off this thread (icon_loader.rs).
    loader: Option<Loader>,
    /// When each kind of slow step was last logged (see `note_slow`).
    slow_logged: HashMap<&'static str, Instant>,
    /// Icons asked for and not back yet.
    icons_pending: HashSet<String>,
    /// Loaded icons' pixels, kept so bitmaps can be remade cheaply when the
    /// render target is recreated.
    icon_pixels: HashMap<String, Pixels>,
    bitmap_generation: u64,
    pins: Vec<Pin>,
    items: Vec<DockItem>,
    signature: String,
    config: Config,
    accent: Color,
    dpi: u32,
    /// The scale the letter font and icon bitmaps were made for.
    made_for_scale: f32,
    monitor: RECT,
    /// Where the dock is when it's not hidden.
    shown: RECT,
    /// Slides down below the screen edge when hidden.
    slide: Slide,
    /// Its right-click menu is open: stay in place under it.
    menu_open: bool,
    covered: bool,
    ticks: u64,
    hovered: Option<usize>,
    /// Where the Start button (setting `dock_start`) was last drawn, and
    /// whether the mouse is over it.
    start_slot: Option<R>,
    start_hovered: bool,
    slots: Vec<R>,
    /// Running (unpinned) apps in the order they first appeared, so icons
    /// don't swap places when you switch between windows.
    running_order: Vec<String>,
}

/// Remove the dock: turned off in the settings flyout, or betterUI quits
/// (right away, instead of leaving it on
/// screen while the taskbar restore settles, about 3 s).
pub fn destroy() {
    // Taken out first: DestroyWindow sends it messages, which must not find it borrowed.
    if let Some(dock) = DOCK.with(|d| d.borrow_mut().take()) {
        unsafe {
            let _ = DestroyWindow(dock.hwnd);
        }
    }
}

/// The dock follows the bar's opacity, but stays at least 40% solid.
fn dock_opacity(bar_opacity: u32) -> f32 {
    bar_opacity.max(40) as f32 / 100.0
}

/// Create the dock, if it's enabled in the settings.
pub fn create() {
    let config = Config::load();
    let exists = DOCK.with(|d| d.try_borrow().map(|d| d.is_some()).unwrap_or(true));
    if !config.dock_enabled || exists {
        return;
    }
    if let Err(e) = create_inner(&config) {
        log::write(&format!("dock could not be created: {e:?}"));
    }
}

fn create_inner(config: &Config) -> Result<()> {
    let class = w!("betterUI.Dock");
    window::register_class(class, Some(wndproc))?;
    let hwnd = window::create(class, w!("betterUI dock"), WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, 0, 0, 100, 60)?;
    window::style(hwnd, DWMWCP_ROUND);
    backdrop::set_blur(hwnd, config.bar_blur);

    let gfx = Gfx::new()?;
    let letter_font = gfx.text_format(TEXT_FONT, 18.0, 600)?;
    let mut dock = Dock {
        hwnd,
        gfx,
        letter_font,
        icons: Icons::new().map_err(|e| log::write(&format!("icons unavailable: {e:?}"))).ok(),
        bitmaps: HashMap::new(),
        icon_misses: HashMap::new(),
        loader: None,
        slow_logged: HashMap::new(),
        icons_pending: HashSet::new(),
        icon_pixels: HashMap::new(),
        bitmap_generation: 0,
        pins: apps::load_pins(),
        items: Vec::new(),
        signature: String::new(),
        config: *config,
        accent: ui::accent(),
        dpi: 0,
        made_for_scale: 0.0,
        monitor: RECT::default(),
        shown: RECT::default(),
        slide: Slide::new(hwnd, TIMER_ANIM),
        menu_open: false,
        covered: false,
        ticks: 0,
        hovered: None,
        start_slot: None,
        start_hovered: false,
        slots: Vec::new(),
        running_order: Vec::new(),
    };
    dock.refresh_items();
    dock.reposition();
    // Start hidden in auto-hide mode, shown otherwise.
    if dock.config.dock_mode == DockMode::AutoHide {
        dock.slide.jump(true, dock.hidden_offset());
    } else {
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNA);
        }
    }
    dock.apply_offset();
    DOCK.with(|d| *d.borrow_mut() = Some(dock));
    unsafe {
        SetTimer(hwnd, TIMER_POLL, POLL_MS, None);
    }
    Ok(())
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    window::watch_minimize(hwnd, msg, wp);
    if msg == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE);
    }
    if msg == WM_RBUTTONUP {
        context_menu(hwnd, lp);
        return LRESULT(0);
    }
    window::dispatch(&DOCK, hwnd, msg, wp, lp, Dock::handle)
}

/// Show the right-click menu for what's at `lp` and carry out the choice. The
/// dock isn't borrowed while it's open, so it keeps running.
fn context_menu(hwnd: HWND, lp: LPARAM) {
    let (x, y) = window::client_point(lp);
    if window::with_state(&DOCK, |d| d.on_start_button(x, y)) == Some(true) {
        // Like the Windows Start button: the Win+X menu.
        open_start(true);
        return;
    }
    let opened = window::with_state(&DOCK, |d| {
        let item = d.slot_at(x, y).map(|i| d.items[i].clone());
        d.open_menu(item.as_ref()).map(|menu| (menu, item))
    });
    let Some((menu, item)) = opened.flatten() else { return };
    let chosen = menu.track(hwnd);
    window::with_state(&DOCK, |d| d.menu_closed(chosen, item));
}

/// Settings changed (a right-click menu or the settings flyout): the dock
/// reloads them.
pub fn config_changed() {
    let hwnd = DOCK.with(|d| d.try_borrow().ok().and_then(|d| d.as_ref().map(|d| d.hwnd)));
    if let Some(hwnd) = hwnd {
        unsafe {
            let _ = PostMessageW(hwnd, WM_CONFIG_CHANGED, WPARAM(0), LPARAM(0));
        }
    }
}

impl Dock {
    /// How much bigger than its design size the dock is drawn: the display
    /// scale times the `dock_icon_size` setting, or less if it wouldn't fit
    /// on the monitor.
    fn scale(&self) -> f32 {
        let wanted = self.dpi.max(96) as f32 / 96.0 * self.config.dock_icon_size as f32 / ICON;
        fit_scale(wanted, self.design_width(), (self.monitor.right - self.monitor.left) as f32)
    }

    /// The icons' size in device pixels.
    fn icon_px(&self) -> f32 {
        (ICON * self.scale()).round()
    }

    fn hidden_offset(&self) -> f32 {
        self.size().1 as f32 + MARGIN * self.scale() + 2.0
    }

    /// Width and height in pixels.
    fn size(&self) -> (i32, i32) {
        (self.shown.right - self.shown.left, self.shown.bottom - self.shown.top)
    }

    fn on_start_button(&self, x: f32, y: f32) -> bool {
        self.start_slot.map(|r| r.contains(x, y)).unwrap_or(false)
    }

    fn handle(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_PAINT => window::paint(self.hwnd, "dock", || {
                let started = Instant::now();
                let painted = self.paint();
                self.note_slow("paint", started);
                painted
            }),
            WM_TIMER => match wp.0 {
                TIMER_POLL => self.poll(),
                TIMER_ANIM => self.animate(),
                _ => {}
            },
            WM_ICON_READY => self.icons_ready(),
            WM_CONFIG_CHANGED => {
                // Unreadable file: keep the current settings.
                if let Some(c) = Config::load_checked() {
                    // The poll timer slides the dock to match a new mode.
                    let old = std::mem::replace(&mut self.config, c);
                    backdrop::set_blur(self.hwnd, c.bar_blur);
                    if c.dock_start != old.dock_start {
                        self.show_start_button(c.dock_start);
                    }
                    if c.dock_icon_size != old.dock_icon_size {
                        self.reposition();
                        settings::edge_moved(settings::From::Dock, self.monitor, self.shown.top);
                    }
                    self.invalidate();
                }
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED => self.reposition(),
            WM_DWMCOLORIZATIONCOLORCHANGED => {
                self.accent = ui::accent();
                self.invalidate();
            }
            WM_UNMINIMIZE => {
                window::unminimize(self.hwnd);
                self.reposition();
            }
            WM_LBUTTONUP => {
                let (x, y) = window::client_point(lp);
                if self.on_start_button(x, y) {
                    open_start(false);
                } else if let Some(i) = self.slot_at(x, y) {
                    self.click(i);
                }
            }
            WM_MBUTTONUP => {
                let (x, y) = window::client_point(lp);
                if let Some(path) = self.slot_at(x, y).and_then(|i| self.items[i].launch.clone()) {
                    open_uri(&path);
                }
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }

    fn slot_at(&self, x: f32, y: f32) -> Option<usize> {
        self.slots.iter().position(|r| r.contains(x, y)).filter(|&i| i < self.items.len())
    }

    // ---- Contents -----------------------------------------------------------

    /// Log a dock step that blocked the dock's thread for 30 ms or more (at
    /// most once per 10 s per step), to find what makes the dock feel slow.
    fn note_slow(&mut self, step: &'static str, started: Instant) {
        let ms = started.elapsed().as_millis();
        if ms < 30 {
            return;
        }
        let now = Instant::now();
        if self.slow_logged.get(step).map(|t| now.duration_since(*t).as_secs() < 10).unwrap_or(false) {
            return;
        }
        self.slow_logged.insert(step, now);
        log::write(&format!("dock slow: {step} took {ms} ms ({} items)", self.items.len()));
    }

    /// Pins saved as a Store app's versioned exe path (older betterUI) break
    /// when the app updates. Once the app is running, re-save them by its
    /// AppUserModelID. `items` starts with the pins, in pin order.
    fn upgrade_store_pins(&mut self, items: &[DockItem]) {
        let mut changed = false;
        for (pin, item) in self.pins.iter_mut().zip(items) {
            if pin.path.to_lowercase().starts_with("shell:") || apps::package_family(&pin.path).is_none() {
                continue;
            }
            let Some(&hwnd) = item.windows.first() else { continue };
            if let Some(id) = apps::process_app_id(apps::window_pid(hwnd)) {
                log::write(&format!("dock pin moved to the Store app id {id}"));
                *pin = apps::pin_for_app_id(&id);
                changed = true;
            }
        }
        if changed {
            apps::save_pins(&self.pins);
        }
    }

    fn refresh_items(&mut self) {
        let started = Instant::now();
        let windows = apps::app_windows();
        self.note_slow("listing windows", started);
        let started = Instant::now();
        let items = apps::dock_items(&self.pins, &windows);
        self.upgrade_store_pins(&items);
        let items = stable_order(&mut self.running_order, items);
        self.note_slow("matching windows to pins", started);
        let fg = unsafe { GetForegroundWindow() };
        let signature: String = items
            .iter()
            .map(|i| format!("{}:{}:{};", i.name, i.windows.len(), i.windows.contains(&fg)))
            .collect();
        let count_changed = items.len() != self.items.len()
            || items.iter().zip(&self.items).any(|(a, b)| a.pinned != b.pinned);
        self.items = items;
        if signature != self.signature {
            self.signature = signature;
            if count_changed && self.dpi != 0 {
                self.reposition();
            }
            self.invalidate();
        }
    }

    /// The dock's width at its design size.
    fn design_width(&self) -> f32 {
        let n = self.items.len().max(1) as f32;
        let has_sep = self.items.iter().any(|i| i.pinned) && self.items.iter().any(|i| !i.pinned);
        let start = if self.config.dock_start { SLOT } else { 0.0 };
        2.0 * PAD + start + n * SLOT + if has_sep { SEP } else { 0.0 }
    }

    /// Centre the dock at the bottom of the primary monitor.
    fn reposition(&mut self) {
        let hmon = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
        let m = window::monitor_info(hmon).unwrap_or_default();
        if m.dpi > 0 {
            self.dpi = m.dpi;
        }
        self.monitor = m.rect; // `scale` needs it
        let s = self.scale();
        if s != self.made_for_scale {
            if let Ok(f) = self.gfx.text_format(TEXT_FONT, 13.0 * s, 600) {
                self.letter_font = f;
            }
            // Icons of the old size: drop them rather than keep every size
            // passed through while the setting's slider was dragged.
            let current = format!("{}|", self.icon_px() as i32);
            let keep = |k: &String| k.starts_with(&current);
            self.bitmaps.retain(|k, _| keep(k));
            self.icon_pixels.retain(|k, _| keep(k));
            self.icon_misses.retain(|k, _| keep(k));
            self.made_for_scale = s;
        }
        let width = (self.design_width() * s).round() as i32;
        let height = ((SLOT + 2.0 * PAD) * s).round() as i32;
        let left = m.rect.left + (m.rect.right - m.rect.left - width) / 2;
        let bottom = m.rect.bottom - (MARGIN * s).round() as i32;
        self.shown = RECT { left, top: bottom - height, right: left + width, bottom };
        self.slide.resized(self.hidden_offset());
        self.gfx.resize(width as u32, height as u32);
        self.apply_offset();
        self.invalidate();
    }

    fn apply_offset(&self) {
        let (width, height) = self.size();
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                self.shown.left,
                self.shown.top + self.slide.offset.round() as i32,
                width,
                height,
                window::move_flags(self.menu_open),
            );
        }
    }

    fn invalidate(&self) {
        window::invalidate(self.hwnd);
    }

    // ---- Show / hide ------------------------------------------------------

    fn poll(&mut self) {
        self.ticks += 1;
        if self.ticks.is_multiple_of(10) {
            self.refresh_items();
        }
        if self.config.dock_mode == DockMode::Smart && self.ticks.is_multiple_of(3) {
            let started = Instant::now();
            self.covered = apps::any_window_overlaps(&self.shown);
            self.note_slow("checking for covering windows", started);
        }

        let mut cursor = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut cursor);
        }
        let dock = self.shown;
        let visible = self.slide.shown(self.hidden_offset());
        let in_x = cursor.x >= self.monitor.left && cursor.x < self.monitor.right;
        let at_edge = in_x
            && cursor.y >= self.monitor.bottom - 2
            && cursor.y < self.monitor.bottom + 1
            && cursor.x >= dock.left - 40
            && cursor.x <= dock.right + 40;
        let over = visible
            && cursor.x >= dock.left - 8
            && cursor.x <= dock.right + 8
            && cursor.y >= dock.top - 8
            && cursor.y <= self.monitor.bottom;

        let want_visible = if apps::fullscreen_on(&self.monitor) {
            false
        } else {
            // Its menu or a flyout (its settings) is open: stay with it.
            let keep = visible && (self.menu_open || apps::own_flyout_in_front());
            match self.config.dock_mode {
                DockMode::Always => true,
                DockMode::AutoHide => keep || at_edge || over,
                DockMode::Smart => keep || !self.covered || at_edge || over,
            }
        };
        self.slide.want_visible(want_visible);

        if self.menu_open {
            return; // the icon the menu is for stays highlighted
        }
        // Hover highlight
        let lx = (cursor.x - dock.left) as f32;
        let ly = (cursor.y - (dock.top + self.slide.offset.round() as i32)) as f32;
        let hovered = if visible { self.slot_at(lx, ly) } else { None };
        let start_hovered = visible && self.on_start_button(lx, ly);
        if hovered != self.hovered || start_hovered != self.start_hovered {
            self.hovered = hovered;
            self.start_hovered = start_hovered;
            self.invalidate();
        }
    }

    fn animate(&mut self) {
        let started = Instant::now();
        self.slide.step(self.hidden_offset());
        self.apply_offset();
        self.note_slow("slide animation step", started);
    }

    // ---- Actions ------------------------------------------------------------

    fn click(&mut self, i: usize) {
        let item = self.items[i].clone();
        if item.windows.is_empty() {
            if let Some(path) = &item.launch {
                open_uri(path);
            }
            return;
        }
        unsafe {
            let fg = GetForegroundWindow();
            if item.windows.contains(&fg) {
                if item.windows.len() > 1 {
                    // Several windows: cycle to the one furthest back.
                    activate(*item.windows.last().unwrap());
                } else {
                    let _ = ShowWindowAsync(fg, SW_MINIMIZE);
                }
            } else {
                activate(item.windows[0]);
            }
        }
        self.refresh_items();
    }

    /// The right-click menu for `item` (or the dock itself), for
    /// `context_menu` to show.
    fn open_menu(&mut self, item: Option<&DockItem>) -> Option<Menu> {
        let menu = Menu::new()?;
        if let Some(item) = item {
            if item.launch.is_some() {
                menu.item(MENU_NEW, "New window");
            }
            if item.pinned {
                menu.item(MENU_PIN, "Unpin from dock");
            } else if item.launch.is_some() {
                menu.item(MENU_PIN, "Pin to dock");
            }
            if !item.windows.is_empty() {
                menu.item(MENU_CLOSE, if item.windows.len() > 1 { "Close all windows" } else { "Close window" });
            }
            menu.separator();
        }
        let mode = self.config.dock_mode;
        menu.check(MENU_MODE_SMART, "Hide dock when a window covers it", mode == DockMode::Smart);
        menu.check(MENU_MODE_AUTOHIDE, "Auto-hide dock", mode == DockMode::AutoHide);
        menu.check(MENU_MODE_ALWAYS, "Always show dock", mode == DockMode::Always);
        menu.separator();
        menu.check(MENU_START_BUTTON, "Show Start button", self.config.dock_start);
        menu.separator();
        menu.item(MENU_SETTINGS, "Settings…");
        self.menu_open = true;
        Some(menu)
    }

    /// The menu for `item` closed with `chosen` (0: none).
    fn menu_closed(&mut self, chosen: usize, item: Option<DockItem>) {
        self.menu_open = false;
        match chosen {
            MENU_NEW => {
                if let Some(path) = item.as_ref().and_then(|i| i.launch.clone()) {
                    open_uri(&path);
                }
            }
            MENU_PIN => {
                if let Some(item) = &item {
                    self.toggle_pin(item);
                }
            }
            MENU_CLOSE => {
                for h in item.iter().flat_map(|i| &i.windows) {
                    unsafe {
                        let _ = PostMessageW(*h, WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
            }
            MENU_SETTINGS => self.open_settings(),
            MENU_START_BUTTON => {
                let on = !self.config.dock_start;
                Config::update(|c| c.dock_start = on);
                settings::config_changed();
                self.show_start_button(on);
            }
            id @ (MENU_MODE_SMART | MENU_MODE_AUTOHIDE | MENU_MODE_ALWAYS) => {
                let mode = match id {
                    MENU_MODE_AUTOHIDE => DockMode::AutoHide,
                    MENU_MODE_ALWAYS => DockMode::Always,
                    _ => DockMode::Smart,
                };
                self.config.dock_mode = mode;
                Config::update(|c| c.dock_mode = mode);
                settings::config_changed();
            }
            _ => {}
        }
    }

    /// Open the settings flyout above the dock, centred where it was clicked.
    fn open_settings(&mut self) {
        let mut pt = windows::Win32::Foundation::POINT::default();
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt);
        }
        let top = self.shown.top;
        let anchor = RECT { left: pt.x, top, right: pt.x, bottom: top };
        settings::open(anchor, settings::From::Dock);
    }

    fn show_start_button(&mut self, on: bool) {
        self.config.dock_start = on;
        if !on {
            self.start_slot = None;
        }
        self.reposition();
    }

    fn toggle_pin(&mut self, item: &DockItem) {
        let Some(path) = &item.launch else { return };
        if item.pinned {
            self.pins.retain(|p| &p.path != path);
        } else if path.to_lowercase().starts_with("shell:") {
            // A Store app in the shared host: already its Apps-folder address.
            self.pins.push(apps::pin_from_path(path));
        } else {
            // Pin the exe that starts the app, not a helper that only draws
            // its windows (Steam).
            let launcher = apps::launcher_for(&item.windows);
            let exe = launcher.as_deref().unwrap_or(path);
            // Store apps by their AppUserModelID: their exe path changes
            // with every update.
            let app_id = apps::package_family(exe)
                .and_then(|_| item.windows.first())
                .and_then(|h| apps::process_app_id(apps::window_pid(*h)));
            self.pins.push(match app_id {
                Some(id) => apps::pin_for_app_id(&id),
                None => apps::pin_from_path(exe),
            });
        }
        apps::save_pins(&self.pins);
        self.refresh_items();
        self.reposition();
    }

    // ---- Drawing ------------------------------------------------------------

    fn paint(&mut self) -> Result<()> {
        let (width, height) = self.size();
        if width <= 0 || height <= 0 {
            return Ok(());
        }
        let s = self.scale();
        let frame = self.gfx.begin(self.hwnd, width as u32, height as u32)?;
        if self.gfx.generation != self.bitmap_generation {
            self.bitmaps.clear();
            self.bitmap_generation = self.gfx.generation;
        }
        frame.round_rect(0.0, 0.0, width as f32, height as f32, 0.0, panel_bg(dock_opacity(self.config.bar_opacity)));

        let icon_px = self.icon_px();
        let y = PAD * s;
        let slot_at = |x: f32| R::new(x, y, SLOT * s, SLOT * s);
        let mut x = PAD * s;
        self.start_slot = None;
        if self.config.dock_start {
            let slot = slot_at(x);
            if self.start_hovered {
                draw_hover(&frame, slot, s);
            }
            draw_start_icon(&frame, slot.x + (slot.w - icon_px) / 2.0, slot.y + 3.0 * s, icon_px);
            self.start_slot = Some(slot);
            x += SLOT * s;
        }
        let fg = unsafe { GetForegroundWindow() };
        let items = self.items.clone();
        let first_running = items.iter().position(|i| !i.pinned);
        let mut slots = Vec::with_capacity(items.len());
        for (i, item) in items.iter().enumerate() {
            if i > 0 && first_running == Some(i) {
                // Between pinned and other running apps. Snapped to whole
                // device pixels so it's one crisp line of even thickness at
                // any display scale.
                let w = (2.0 * s).round().max(1.0);
                let left = (x + SEP * s / 2.0 - w / 2.0).round();
                frame.round_rect(left, (y + 8.0 * s).round(), w, ((SLOT - 16.0) * s).round(), 0.0, DIVIDER);
                x += SEP * s;
            }
            let slot = slot_at(x);
            if self.hovered == Some(i) {
                draw_hover(&frame, slot, s);
            }
            self.draw_item(&frame, item, slot, item.windows.contains(&fg));
            slots.push(slot);
            x += SLOT * s;
        }
        self.slots = slots;
        self.gfx.end(frame)
    }

    /// One app: its icon and, if it's running, the mark under it.
    fn draw_item(&mut self, frame: &Frame, item: &DockItem, slot: R, focused: bool) {
        let (s, icon_px) = (self.scale(), self.icon_px());
        // Whole pixels, so the icon (already sized to icon_px) is drawn 1:1.
        let ix = (slot.x + (slot.w - icon_px) / 2.0).round();
        let iy = (slot.y + 3.0 * s).round();
        let running = !item.windows.is_empty();
        match self.icon_for(item, icon_px as i32, frame) {
            IconState::Ready(bmp) => frame.draw_icon(&bmp, ix, iy, icon_px, if running { 1.0 } else { 0.9 }),
            // Still loading (usually a few milliseconds): leave the slot
            // empty rather than flash a letter.
            IconState::Loading => {}
            IconState::Missing => {
                // No icon available: a tile with the app's first letter.
                frame.round_rect(ix, iy, icon_px, icon_px, 9.0 * s, Color(1.0, 1.0, 1.0, 0.14));
                let letter: String = item.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                if let Ok(t) = self.gfx.text(&letter, &self.letter_font, icon_px) {
                    frame.text(&t, ix + (icon_px - t.width) / 2.0, iy, FG);
                }
            }
        }
        if running {
            let (w, color) = if focused { (10.0 * s, self.accent) } else { (4.0 * s, DIM) };
            frame.round_rect(slot.x + (slot.w - w) / 2.0, slot.y + slot.h - 5.0 * s, w, 3.0 * s, 1.5 * s, color);
        }
    }

    fn icon_for(&mut self, item: &DockItem, size: i32, frame: &Frame) -> IconState {
        let (base, source) = match (&item.launch, item.windows.first()) {
            (Some(path), _) => (path.to_lowercase(), Source::Path(path.clone())),
            (None, Some(h)) => (format!("hwnd:{}", h.0 as isize), Source::Window(h.0 as isize)),
            (None, None) => return IconState::Missing,
        };
        let key = format!("{size}|{base}");
        if let Some(Some(bmp)) = self.bitmaps.get(&key) {
            return IconState::Ready(bmp.clone());
        }
        if let Some(pixels) = self.icon_pixels.get(&key) {
            let bmp = self.icons.as_ref().and_then(|i| i.bitmap_from_pixels(pixels)).and_then(|src| frame.bitmap(&src).ok());
            if let Some(bmp) = bmp {
                self.bitmaps.insert(key, Some(bmp.clone()));
                return IconState::Ready(bmp);
            }
        }
        if self.icons_pending.contains(&key) {
            return IconState::Loading;
        }
        if let Some(missed) = self.icon_misses.get(&key) {
            if missed.elapsed() < std::time::Duration::from_secs(3) {
                return IconState::Missing;
            }
        }
        if self.loader.is_none() {
            self.loader = Some(Loader::start(self.hwnd, WM_ICON_READY));
        }
        // Packaged desktop apps (Photos) often have no icon in their exe, so the
        // shell gives a generic one; their Apps-folder entry has the real one.
        let packaged = match (&source, item.windows.first()) {
            (Source::Path(p), Some(h)) if p.to_lowercase().contains("\\windowsapps\\") => apps::process_app_id(apps::window_pid(*h)),
            _ => None,
        };
        let source = packaged.map(|id| Source::Path(format!("shell:AppsFolder\\{id}"))).unwrap_or(source);
        if let Some(loader) = &self.loader {
            self.icons_pending.insert(key.clone());
            loader.request(Request { key, source, size });
        }
        IconState::Loading
    }

    /// Icons the loader finished: keep their pixels (or note the miss, to
    /// retry in 3 s) and redraw.
    fn icons_ready(&mut self) {
        let done = match &self.loader {
            Some(loader) => loader.take_done(),
            None => return,
        };
        if done.is_empty() {
            return;
        }
        let current = format!("{}|", self.icon_px() as i32);
        for loaded in done {
            self.icons_pending.remove(&loaded.key);
            if !loaded.key.starts_with(&current) {
                continue; // asked for before the icon size changed
            }
            match loaded.pixels {
                Some(pixels) => {
                    self.icon_misses.remove(&loaded.key);
                    self.icon_pixels.insert(loaded.key, pixels);
                }
                None => {
                    self.icon_misses.insert(loaded.key, Instant::now());
                }
            }
        }
        // Forget icons of windows that have closed.
        if self.icon_pixels.len() + self.icon_misses.len() > 64 {
            let live: HashSet<String> = self
                .items
                .iter()
                .flat_map(|i| i.windows.iter().map(|h| format!("hwnd:{}", h.0 as isize)).chain(i.launch.iter().map(|p| p.to_lowercase())))
                .collect();
            let keep = |k: &String| k.split_once('|').is_some_and(|(_, b)| live.contains(b));
            self.icon_pixels.retain(|k, _| keep(k));
            self.bitmaps.retain(|k, _| keep(k));
            self.icon_misses.retain(|k, _| keep(k));
        }
        self.invalidate();
    }
}

/// The highlight behind the icon under the mouse.
fn draw_hover(frame: &Frame, slot: R, s: f32) {
    frame.round_rect(slot.x + 2.0 * s, slot.y, slot.w - 4.0 * s, slot.h, 10.0 * s, FAINT);
}

/// The Start button's icon: the Windows 11 logo, four square panes in a
/// 2 x 2 grid, in the blue the Windows taskbar uses.
fn draw_start_icon(frame: &Frame, x: f32, y: f32, size: f32) {
    // App icon artwork fills ~90% of its square (measured on the real PC); a
    // solid logo reads larger, so it stays a touch under that.
    let grid = (size * 0.88).round();
    let gap = (grid / 14.0).round().max(1.0);
    let pane = ((grid - gap) / 2.0).floor().max(2.0);
    let total = 2.0 * pane + gap;
    let left = (x + (size - total) / 2.0).round();
    let top = (y + (size - total) / 2.0).round();
    for row in 0..2 {
        for col in 0..2 {
            frame.round_rect(
                left + col as f32 * (pane + gap),
                top + row as f32 * (pane + gap),
                pane,
                pane,
                pane * 0.08,
                START_BLUE,
            );
        }
    }
}

/// Open the Start menu (or with `power_menu`, the Win+X menu) by pressing
/// the Windows key for the user: the same path as the keyboard, which
/// works while betterUI keeps the Windows taskbar hidden.
fn open_start(power_menu: bool) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_LWIN, VK_X,
    };
    let key = |vk: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() },
        },
    };
    let inputs: Vec<INPUT> = if power_menu {
        vec![key(VK_LWIN, false), key(VK_X, false), key(VK_X, true), key(VK_LWIN, true)]
    } else {
        vec![key(VK_LWIN, false), key(VK_LWIN, true)]
    };
    unsafe {
        let sent = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        if sent as usize != inputs.len() {
            log::write("could not open Start from the dock (SendInput was blocked)");
        }
    }
}

enum IconState {
    Ready(ID2D1Bitmap),
    Loading,
    Missing,
}

/// Bring another app's window to the front. Never waits for the app, which
/// may have stopped responding.
unsafe fn activate(hwnd: HWND) {
    if IsIconic(hwnd).as_bool() {
        let _ = ShowWindowAsync(hwnd, SW_RESTORE);
    }
    let _ = SetForegroundWindow(hwnd);
}

/// The largest scale up to `wanted` at which a dock `design_width` wide fits
/// on a monitor `monitor_width` pixels wide (0: not known yet).
fn fit_scale(wanted: f32, design_width: f32, monitor_width: f32) -> f32 {
    if monitor_width <= 0.0 {
        return wanted;
    }
    wanted.min((monitor_width - 2.0 * MARGIN) / design_width)
}

/// Windows are listed front-most first, which changes every time focus
/// moves. Keep pinned apps in pin order and running apps in the order they
/// were first seen (`order`), like the taskbar.
fn stable_order(order: &mut Vec<String>, items: Vec<DockItem>) -> Vec<DockItem> {
    // What starts the app says which app it is. Only one that can't be
    // started is known by its window.
    let key = |i: &DockItem| {
        i.launch.clone().unwrap_or_else(|| format!("hwnd:{}", i.windows.first().map_or(0, |h| h.0 as isize)))
    };
    let (pinned, mut running): (Vec<DockItem>, Vec<DockItem>) = items.into_iter().partition(|i| i.pinned);
    let keys: Vec<String> = running.iter().map(key).collect();
    order.retain(|k| keys.contains(k));
    for k in keys {
        if !order.contains(&k) {
            order.push(k);
        }
    }
    running.sort_by_key(|i| order.iter().position(|k| *k == key(i)));
    pinned.into_iter().chain(running).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_dock_shrinks_to_fit_its_monitor() {
        // Room to spare: the size asked for. 16 apps at 64 px and 125%: less.
        assert_eq!(fit_scale(1.0, 400.0, 1920.0), 1.0);
        let s = fit_scale(1.25 * 64.0 / ICON, 743.0, 1920.0);
        assert!(s > 2.0 && 743.0 * s <= 1920.0, "{s}");
        assert_eq!(fit_scale(1.5, 743.0, 0.0), 1.5);
    }

    #[test]
    fn a_store_app_keeps_its_place_when_you_switch_between_its_windows() {
        let window = |h: usize, id: &str| apps::AppWindow {
            hwnd: HWND(h as *mut _),
            exe: "c:\\windows\\system32\\applicationframehost.exe".into(),
            app_id: Some(id.into()),
        };
        let mut order = Vec::new();
        for front in [[1, 2], [2, 1]] {
            let [a, b] = front.map(|h| window(h, "Calculator_x!App"));
            let items = stable_order(&mut order, apps::dock_items(&[], &[a, b, window(3, "Store_x!App")]));
            let first = items[0].launch.as_deref();
            assert_eq!(first, Some("shell:AppsFolder\\Calculator_x!App"), "front window {}", front[0]);
        }
    }
}
