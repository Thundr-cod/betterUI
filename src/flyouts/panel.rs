// The Bluetooth dropdown and the control center. They share one window
// (only one flyout is open at a time) and differ only in what they lay out.
//
// Bluetooth:      on/off switch, paired devices with connection status,
//                 link to Bluetooth settings.
// Control center: Wi-Fi / Bluetooth / Settings tiles, brightness slider
//                 (external monitors with DDC/CI), volume slider.
//
// Radio and Bluetooth queries can take up to a second, so they run on a
// background thread and the result is posted back to the window; the UI
// never waits on them.

use std::cell::RefCell;
use std::sync::mpsc::{channel, Receiver, Sender};

use windows::core::{w, Result};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::{
    PostMessageW, WM_ACTIVATE, WM_APP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT,
    WM_TIMER,
};

use super::audio::WM_AUDIO_CHANGED;
use super::popup::{self, Popup};
use super::widgets::{self, Item, SliderStyle, Sliders};
use crate::log;
use crate::system::audio::{Audio, Flow, Level};
use crate::system::bluetooth::{self, BtDevice};
use crate::system::brightness;
use crate::system::radios::{self, RadioStates};
use crate::ui::render::{Color, Gfx, ICON_FONT, TEXT_FONT};
use crate::ui::{self, window, R, DIM, FAINT, FG, ICON_BLUETOOTH, ICON_WIFI};

const WM_PANEL_DATA: u32 = WM_APP + 10;
const TIMER_REFRESH: usize = 1;
const MAX_DEVICES: usize = 8;

// Segoe Fluent Icons
const ICON_SETTINGS: &str = "\u{E713}";
const ICON_BRIGHTNESS: &str = "\u{E706}";
const ICON_CHEVRON: &str = "\u{E76C}";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Bluetooth,
    ControlCenter,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SliderId {
    Brightness,
    Volume,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    WifiTile,
    BluetoothTile,
    SettingsTile,
    BluetoothSwitch,
    Link(&'static str),
    Slider(SliderId),
    Mute,
}

/// Result of a background query.
struct Fetched {
    /// `Panel::toggles` when the fetch started, and whether it was a toggle's.
    toggles: u32,
    from_toggle: bool,
    radios: RadioStates,
    devices: Option<Vec<BtDevice>>,
    brightness: Option<Option<f32>>,
}

/// A radio switch to make on the toggle thread.
type Job = Box<dyn FnOnce() -> Fetched + Send>;

struct Fonts {
    text: IDWriteTextFormat,
    bold: IDWriteTextFormat,
    small: IDWriteTextFormat,
    icon: IDWriteTextFormat,
    icon_small: IDWriteTextFormat,
}

struct Panel {
    popup: Popup,
    notify: HWND,
    fonts: Fonts,
    kind: Kind,
    audio: Option<Audio>,
    tx: Sender<Fetched>,
    rx: Receiver<Fetched>,
    /// The thread that switches radios, started by the first click. One
    /// thread, so quick clicks are carried out in the order they were made
    /// and the last one wins.
    toggler: Option<Sender<Job>>,
    fetching: bool,
    /// Radio toggles started, and how many are still running. A plain
    /// refresh that started before a toggle, or runs during one, may read
    /// the old state, so its radio states are ignored.
    toggles: u32,
    toggling: u32,
    loaded: bool,
    radios: RadioStates,
    devices: Vec<BtDevice>,
    brightness: Option<f32>,
    brightness_known: bool,
    /// Work area of the monitor the panel last opened on; brightness is read
    /// and set on that monitor.
    monitor: RECT,
    volume: Option<Level>,
    accent: Color,
    hits: Vec<(R, Hit)>,
    sliders: Sliders<SliderId>,
}

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

/// Open `kind` under `anchor`, or close it if it's already showing.
pub fn toggle(kind: Kind, anchor: RECT, notify: HWND, bar_opacity: u32) {
    if let Err(e) = ensure_created(notify) {
        log::write(&format!("panel could not be created: {e:?}"));
        return;
    }
    window::with_state(&PANEL, |p| {
        // The bar that opened it now: bars are remade when monitors change.
        p.notify = notify;
        if p.popup.visible() && p.kind == kind {
            p.hide();
        } else {
            p.kind = kind;
            p.popup.set_opacity(bar_opacity);
            p.show(anchor);
        }
    });
}

pub fn hide() {
    window::with_state(&PANEL, |p| p.hide());
}

fn ensure_created(notify: HWND) -> Result<()> {
    if PANEL.with(|c| c.borrow().is_some()) {
        return Ok(());
    }
    let popup = Popup::new(w!("betterUI.Panel"), w!("betterUI panel"), Some(wndproc), Some((TIMER_REFRESH, 2000)))?;
    let fonts = make_fonts(&popup.gfx, 1.0)?;
    let (tx, rx) = channel();
    let panel = Panel {
        popup,
        notify,
        fonts,
        kind: Kind::ControlCenter,
        audio: Audio::new().ok(),
        tx,
        rx,
        toggler: None,
        fetching: false,
        toggles: 0,
        toggling: 0,
        loaded: false,
        radios: RadioStates::default(),
        devices: Vec::new(),
        brightness: None,
        brightness_known: false,
        monitor: RECT::default(),
        volume: None,
        accent: ui::accent(),
        hits: Vec::new(),
        sliders: Sliders::new(),
    };
    PANEL.with(|c| *c.borrow_mut() = Some(panel));
    Ok(())
}

fn make_fonts(gfx: &Gfx, s: f32) -> Result<Fonts> {
    Ok(Fonts {
        text: gfx.text_format(TEXT_FONT, 13.0 * s, 400)?,
        bold: gfx.text_format(TEXT_FONT, 14.0 * s, 600)?,
        small: gfx.text_format(TEXT_FONT, 12.0 * s, 400)?,
        icon: gfx.text_format(ICON_FONT, 16.0 * s, 400)?,
        icon_small: gfx.text_format(ICON_FONT, 11.0 * s, 400)?,
    })
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    window::dispatch(&PANEL, hwnd, msg, wp, lp, Panel::handle)
}

/// Run `jobs` one after another on a background thread (with COM ready for
/// the WinRT calls) and post each result back to the panel window.
fn spawn_jobs(hwnd: HWND, tx: Sender<Fetched>, jobs: impl IntoIterator<Item = Job> + Send + 'static) {
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        for job in jobs {
            let _ = tx.send(job());
            unsafe {
                let _ = PostMessageW(HWND(hwnd_raw as *mut _), WM_PANEL_DATA, WPARAM(0), LPARAM(0));
            }
        }
    });
}

impl Panel {
    fn scale(&self) -> f32 {
        self.popup.scale()
    }

    fn width_for(&self) -> f32 {
        match self.kind {
            Kind::Bluetooth => 320.0,
            Kind::ControlCenter => 360.0,
        }
    }

    fn fetch(&mut self, with_brightness: bool) {
        if self.fetching {
            return;
        }
        self.fetching = true;
        let want_devices = self.kind == Kind::Bluetooth;
        let monitor = self.monitor;
        let toggles = self.toggles;
        let job: Job = Box::new(move || Fetched {
            toggles,
            from_toggle: false,
            radios: radios::states(),
            devices: if want_devices { Some(bluetooth::paired()) } else { None },
            brightness: if with_brightness { Some(brightness::read(monitor)) } else { None },
        });
        spawn_jobs(self.popup.hwnd, self.tx.clone(), [job]);
    }

    fn show(&mut self, anchor: RECT) {
        let (work, dpi_changed) = self.popup.locate(&anchor);
        if dpi_changed {
            match make_fonts(&self.popup.gfx, self.scale()) {
                Ok(f) => self.fonts = f,
                Err(e) => log::write(&format!("panel fonts failed: {e:?}")),
            }
        }
        self.accent = ui::accent();
        self.volume = self.audio.as_ref().and_then(|a| a.level(Flow::Output));
        if work != self.monitor {
            // Another monitor: its brightness is its own.
            self.monitor = work;
            self.brightness = None;
            self.brightness_known = false;
        }
        self.fetch(!self.brightness_known);

        let w = (self.width_for() * self.scale()).round() as i32;
        let h = self.measure_height();
        self.popup.show(&anchor, &work, w, h);
    }

    fn hide(&mut self) {
        self.popup.hide();
        self.sliders.release();
    }

    fn fit_height(&mut self) {
        let h = self.measure_height();
        self.popup.resize(self.popup.width, h);
    }

    fn handle(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_PAINT => {
                let hwnd = self.popup.hwnd;
                window::paint(hwnd, "panel", || self.paint());
                Some(LRESULT(0))
            }
            m if popup::wants_close(m, wp) => {
                self.hide();
                if m == WM_ACTIVATE { None } else { Some(LRESULT(0)) }
            }
            WM_PANEL_DATA => {
                while let Ok(f) = self.rx.try_recv() {
                    self.fetching = false;
                    self.loaded = true;
                    if f.from_toggle {
                        self.toggling = self.toggling.saturating_sub(1);
                    }
                    let current = f.toggles == self.toggles && (f.from_toggle || self.toggling == 0);
                    if current {
                        self.radios = f.radios;
                    }
                    if let Some(d) = f.devices {
                        self.devices = d;
                    }
                    if let Some(b) = f.brightness {
                        self.brightness = b;
                        self.brightness_known = true;
                    }
                }
                if !self.sliders.dragging() {
                    self.fit_height();
                    self.popup.invalidate();
                }
                Some(LRESULT(0))
            }
            WM_TIMER => {
                if !self.sliders.dragging() {
                    self.volume = self.audio.as_ref().and_then(|a| a.level(Flow::Output));
                    self.fetch(false);
                    self.popup.invalidate();
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN => {
                let (x, y) = window::client_point(lp);
                self.mouse_down(x, y);
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE => {
                self.drag_to(window::client_point(lp).0);
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                self.sliders.release();
                Some(LRESULT(0))
            }
            WM_MOUSEWHEEL => {
                let (x, y) = window::wheel_point(self.popup.hwnd, lp);
                let id = self.hits.iter().find_map(|(r, h)| match h {
                    Hit::Slider(id) if r.contains(x, y) => Some(*id),
                    Hit::Mute if r.contains(x, y) => Some(SliderId::Volume),
                    _ => None,
                });
                if let Some(id) = id {
                    let v = self.value_of(id) + window::wheel_notches(wp) * 0.02;
                    self.set_value(id, v);
                }
                Some(LRESULT(0))
            }
            _ => None,
        }
    }

    fn value_of(&self, id: SliderId) -> f32 {
        match id {
            SliderId::Brightness => self.brightness.unwrap_or(0.0),
            SliderId::Volume => self.volume.map(|l| l.volume).unwrap_or(0.0),
        }
    }

    fn audio_changed(&self) {
        unsafe {
            let _ = PostMessageW(self.notify, WM_AUDIO_CHANGED, WPARAM(0), LPARAM(0));
        }
    }

    fn set_value(&mut self, id: SliderId, v: f32) {
        let v = v.clamp(0.0, 1.0);
        match id {
            SliderId::Brightness => {
                self.brightness = Some(v);
                brightness::set(self.monitor, v);
            }
            SliderId::Volume => {
                if let Some(a) = &self.audio {
                    a.set_volume(Flow::Output, v);
                }
                if let Some(l) = self.volume.as_mut() {
                    l.volume = v;
                    if v > 0.0 {
                        l.muted = false;
                    }
                }
                self.audio_changed();
            }
        }
        self.popup.invalidate();
    }

    /// Move the slider being dragged (if any) to the mouse at `x`.
    fn drag_to(&mut self, x: f32) {
        if let Some((id, v)) = self.sliders.drag_value(x) {
            self.set_value(id, v);
        }
    }

    fn toggle_radio(&mut self, kind: radios::Kind) {
        let current = match kind {
            radios::Kind::Wifi => self.radios.wifi,
            radios::Kind::Bluetooth => self.radios.bluetooth,
        };
        let Some(on) = current else { return };
        // Show the new state right away; the background result confirms it.
        match kind {
            radios::Kind::Wifi => self.radios.wifi = Some(!on),
            radios::Kind::Bluetooth => self.radios.bluetooth = Some(!on),
        }
        self.popup.invalidate();
        let want_devices = self.kind == Kind::Bluetooth;
        self.fetching = true;
        self.toggles += 1;
        self.toggling += 1;
        let toggles = self.toggles;
        let toggler = self.toggler.get_or_insert_with(|| {
            let (jobs, queue) = channel();
            spawn_jobs(self.popup.hwnd, self.tx.clone(), queue);
            jobs
        });
        let _ = toggler.send(Box::new(move || {
            radios::set(kind, !on);
            Fetched {
                toggles,
                from_toggle: true,
                radios: radios::states(),
                devices: if want_devices { Some(bluetooth::paired()) } else { None },
                brightness: None,
            }
        }));
    }

    fn mouse_down(&mut self, x: f32, y: f32) {
        let Some(hit) = self.hits.iter().find(|(r, _)| r.contains(x, y)).map(|(_, h)| *h) else {
            return;
        };
        match hit {
            Hit::WifiTile => {
                if self.radios.wifi.is_some() {
                    self.toggle_radio(radios::Kind::Wifi);
                } else {
                    self.hide();
                    popup::open_uri("ms-settings:network");
                }
            }
            Hit::BluetoothTile | Hit::BluetoothSwitch => {
                if self.radios.bluetooth.is_some() {
                    self.toggle_radio(radios::Kind::Bluetooth);
                } else {
                    self.hide();
                    popup::open_uri("ms-settings:bluetooth");
                }
            }
            Hit::SettingsTile => {
                self.hide();
                popup::open_uri("ms-settings:");
            }
            Hit::Link(uri) => {
                self.hide();
                popup::open_uri(uri);
            }
            Hit::Mute => {
                if let (Some(a), Some(l)) = (&self.audio, self.volume.as_mut()) {
                    l.muted = !l.muted;
                    a.set_muted(Flow::Output, l.muted);
                }
                self.audio_changed();
                self.popup.invalidate();
            }
            Hit::Slider(id) => {
                self.sliders.grab(self.popup.hwnd, id);
                self.drag_to(x);
            }
        }
    }

    // ---- Layout ------------------------------------------------------------

    fn measure_height(&mut self) -> i32 {
        let layout = self.layout();
        self.popup.height_of(layout)
    }

    fn layout(&mut self) -> Result<(Vec<Item>, f32)> {
        let mut items = Vec::new();
        let mut hits = Vec::new();
        let mut tracks = Vec::new();
        let h = match self.kind {
            Kind::Bluetooth => self.layout_bluetooth(&mut items, &mut hits)?,
            Kind::ControlCenter => self.layout_control_center(&mut items, &mut hits, &mut tracks)?,
        };
        self.hits = hits;
        self.sliders.set_tracks(tracks);
        Ok((items, h))
    }

    fn state_text(&self, state: Option<bool>) -> &'static str {
        if !self.loaded {
            "…"
        } else {
            match state {
                Some(true) => "On",
                Some(false) => "Off",
                None => "Unavailable",
            }
        }
    }

    fn switch(&self, items: &mut Vec<Item>, x: f32, y: f32, on: bool) {
        let s = self.scale();
        let (w, h) = (40.0 * s, 20.0 * s);
        if on {
            items.push(Item::Rect(R::new(x, y, w, h), h / 2.0, self.accent));
            items.push(Item::Circle(x + w - h / 2.0, y + h / 2.0, 6.0 * s, Color(0.05, 0.05, 0.07, 1.0)));
        } else {
            items.push(Item::Rect(R::new(x, y, w, h), h / 2.0, Color(1.0, 1.0, 1.0, 0.16)));
            items.push(Item::Circle(x + h / 2.0, y + h / 2.0, 6.0 * s, DIM));
        }
    }

    fn layout_bluetooth(&self, items: &mut Vec<Item>, hits: &mut Vec<(R, Hit)>) -> Result<f32> {
        let s = self.scale();
        let gfx = &self.popup.gfx;
        let w = self.width_for() * s;
        let pad = 14.0 * s;
        let inner = w - 2.0 * pad;
        let mut y = pad;

        // Header: title + switch
        let title = gfx.text("Bluetooth", &self.fonts.bold, 28.0 * s)?;
        items.push(Item::Text(title, pad, y, FG));
        if self.radios.bluetooth.is_some() {
            let sx = w - pad - 40.0 * s;
            self.switch(items, sx, y + 4.0 * s, self.radios.bluetooth == Some(true));
            hits.push((R::new(sx - 6.0 * s, y, 52.0 * s, 28.0 * s), Hit::BluetoothSwitch));
        }
        y += 36.0 * s;

        let message = if !self.loaded {
            Some("Loading…")
        } else if self.radios.bluetooth.is_none() {
            Some("Bluetooth isn't available on this PC")
        } else if self.radios.bluetooth == Some(false) {
            Some("Turn on Bluetooth to use your devices")
        } else if self.devices.is_empty() {
            Some("No paired devices")
        } else {
            None
        };
        if let Some(m) = message {
            let t = gfx.text(m, &self.fonts.text, 32.0 * s)?;
            items.push(Item::Text(t, pad, y, DIM));
            y += 36.0 * s;
        } else {
            for dev in self.devices.iter().take(MAX_DEVICES) {
                let row = R::new(pad, y, inner, 40.0 * s);
                if dev.connected {
                    items.push(Item::Rect(row, 6.0 * s, FAINT));
                }
                let icon = gfx.text(ICON_BLUETOOTH, &self.fonts.icon, row.h)?;
                items.push(Item::Text(icon, row.x + 10.0 * s, row.y, if dev.connected { self.accent } else { DIM }));
                let status = gfx.text(if dev.connected { "Connected" } else { "Not connected" }, &self.fonts.small, row.h)?;
                let status_x = row.x + row.w - 10.0 * s - status.width;
                let name_x = row.x + 40.0 * s;
                let name = gfx.text_fit(&dev.name, &self.fonts.text, status_x - name_x - 10.0 * s, row.h)?;
                items.push(Item::Text(name, name_x, row.y, if dev.connected { FG } else { DIM }));
                items.push(Item::Text(status, status_x, row.y, DIM));
                y += 42.0 * s;
            }
        }

        // Footer link
        y += 4.0 * s;
        items.push(Item::Rect(R::new(pad, y, inner, 1.0 * s), 0.0, FAINT));
        y += 6.0 * s;
        let row = R::new(pad, y, inner, 34.0 * s);
        let t = gfx.text("Bluetooth settings", &self.fonts.text, row.h)?;
        items.push(Item::Text(t, row.x + 10.0 * s, row.y, FG));
        let chev = gfx.text(ICON_CHEVRON, &self.fonts.icon_small, row.h)?;
        let cx = row.x + row.w - 10.0 * s - chev.width;
        items.push(Item::Text(chev, cx, row.y, DIM));
        hits.push((row, Hit::Link("ms-settings:bluetooth")));
        y += row.h + pad - 4.0 * s;
        Ok(y)
    }

    fn layout_control_center(
        &self,
        items: &mut Vec<Item>,
        hits: &mut Vec<(R, Hit)>,
        tracks: &mut Vec<(SliderId, f32, f32)>,
    ) -> Result<f32> {
        let s = self.scale();
        let gfx = &self.popup.gfx;
        let w = self.width_for() * s;
        let pad = 14.0 * s;
        let inner = w - 2.0 * pad;
        let mut y = pad;

        // Tiles
        let gap = 8.0 * s;
        let tile_w = (inner - 2.0 * gap) / 3.0;
        let tile_h = 76.0 * s;
        let tiles: [(&str, &str, Option<bool>, Hit, bool); 3] = [
            (ICON_WIFI, "Wi-Fi", self.radios.wifi, Hit::WifiTile, true),
            (ICON_BLUETOOTH, "Bluetooth", self.radios.bluetooth, Hit::BluetoothTile, true),
            (ICON_SETTINGS, "Settings", None, Hit::SettingsTile, false),
        ];
        for (i, (icon, label, state, hit, is_radio)) in tiles.iter().enumerate() {
            let r = R::new(pad + i as f32 * (tile_w + gap), y, tile_w, tile_h);
            let on = *is_radio && *state == Some(true);
            let (bg, fg, sub) = if on {
                (self.accent, Color(0.05, 0.05, 0.07, 1.0), Color(0.05, 0.05, 0.07, 0.75))
            } else {
                (FAINT, FG, DIM)
            };
            items.push(Item::Rect(r, 8.0 * s, bg));
            let ic = gfx.text(icon, &self.fonts.icon, 24.0 * s)?;
            items.push(Item::Text(ic, r.x + 12.0 * s, r.y + 10.0 * s, fg));
            let lt = gfx.text_fit(label, &self.fonts.text, r.w - 20.0 * s, 18.0 * s)?;
            items.push(Item::Text(lt, r.x + 12.0 * s, r.y + 38.0 * s, fg));
            let st = if *is_radio { self.state_text(*state) } else { "Open" };
            let stt = gfx.text_fit(st, &self.fonts.small, r.w - 20.0 * s, 16.0 * s)?;
            items.push(Item::Text(stt, r.x + 12.0 * s, r.y + 55.0 * s, sub));
            hits.push((r, *hit));
        }
        y += tile_h + 14.0 * s;

        // Sliders: a title, then [icon] [=====o-----] [ 42 ]
        let style = SliderStyle {
            gfx,
            icon_font: &self.fonts.icon,
            text_font: &self.fonts.text,
            accent: self.accent,
            scale: s,
            pad,
            width: w,
        };
        let mut slider = |items: &mut Vec<Item>, id: SliderId, title: &str, glyph: &str, value: f32, muted: bool, y: &mut f32| -> Result<()> {
            let t = gfx.text(title, &self.fonts.small, 18.0 * s)?;
            items.push(Item::Text(t, pad, *y, DIM));
            *y += 20.0 * s;
            let sl = widgets::slider(&style, items, *y, glyph, value, muted)?;
            if id == SliderId::Volume {
                hits.push((sl.button, Hit::Mute));
            }
            hits.push((sl.track_hit, Hit::Slider(id)));
            tracks.push((id, sl.track_x, sl.track_w));
            *y += 32.0 * s + 12.0 * s;
            Ok(())
        };

        if let Some(b) = self.brightness {
            slider(items, SliderId::Brightness, "Brightness", ICON_BRIGHTNESS, b, false, &mut y)?;
        }
        match self.volume {
            Some(l) => slider(items, SliderId::Volume, "Volume", ui::volume_glyph(l.volume, l.muted), l.volume, l.muted, &mut y)?,
            None => {
                let t = gfx.text("No audio output device", &self.fonts.text, 28.0 * s)?;
                items.push(Item::Text(t, pad, y, DIM));
                y += 34.0 * s;
            }
        }
        y += pad - 12.0 * s;
        Ok(y)
    }

    fn paint(&mut self) -> Result<()> {
        let (items, _) = self.layout()?;
        self.popup.paint_items(&items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jobs_run_one_at_a_time_in_order() {
        let (tx, rx) = channel();
        let jobs = (1..=3u32).map(|n| -> Job {
            Box::new(move || {
                // The first is the slowest: side by side it would finish last.
                std::thread::sleep(std::time::Duration::from_millis(60 / n as u64));
                Fetched { toggles: n, from_toggle: true, radios: RadioStates::default(), devices: None, brightness: None }
            })
        });
        spawn_jobs(HWND::default(), tx, jobs.collect::<Vec<_>>());
        assert_eq!(rx.iter().map(|f| f.toggles).collect::<Vec<_>>(), [1, 2, 3]);
    }
}
