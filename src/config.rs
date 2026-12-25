// User settings, stored as plain `key = value` lines in
// %APPDATA%\betterUI\config.ini so they can also be edited by hand.

use std::fs;
use std::ops::RangeInclusive;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Config {
    /// Bar background opacity, 0-100 (%). 100 = solid.
    pub bar_opacity: u32,
    /// Blur whatever is behind the bar (acrylic glass).
    pub bar_blur: bool,
    /// Show the dock at the bottom of the screen.
    pub dock_enabled: bool,
    pub dock_mode: DockMode,
    /// A Start button at the left end of the dock.
    pub dock_start: bool,
    /// When the top bar hides (same choices as the dock; default: always shown).
    pub bar_mode: DockMode,
    /// Collect tray icons for the bar's tray dropdown.
    pub tray_enabled: bool,
    /// Height of the top bar in logical pixels (times the display scale).
    /// Its text and buttons grow and shrink with it.
    pub bar_height: u32,
    /// Size of the dock's app icons in logical pixels (times the display
    /// scale). The dock grows and shrinks with them.
    pub dock_icon_size: u32,
}

/// The bar heights and dock icon sizes allowed, so a hand-edited config.ini
/// can't make a 0 px or screen-sized bar.
pub const BAR_HEIGHTS: RangeInclusive<u32> = 24..=48;
pub const DOCK_ICON_SIZES: RangeInclusive<u32> = 24..=64;
pub const DEFAULT_BAR_HEIGHT: u32 = 32;
pub const DEFAULT_DOCK_ICON_SIZE: u32 = 30;

/// A size read from config.ini (optionally ending in "px"), kept in `range`.
fn parse_size(value: &str, range: &RangeInclusive<u32>) -> Option<u32> {
    let v = value.trim_end_matches("px").trim().parse::<u32>().ok()?;
    Some(v.clamp(*range.start(), *range.end()))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DockMode {
    /// Visible unless a window overlaps it; mouse at the bottom edge brings it back.
    Smart,
    /// Hidden until the mouse touches the bottom edge.
    AutoHide,
    /// Always visible.
    Always,
}

impl DockMode {
    pub fn as_str(self) -> &'static str {
        match self {
            DockMode::Smart => "smart",
            DockMode::AutoHide => "autohide",
            DockMode::Always => "always",
        }
    }

    /// The mode named `value`, or `default` for anything else.
    fn parse(value: &str, default: DockMode) -> DockMode {
        match value {
            "smart" => DockMode::Smart,
            "autohide" => DockMode::AutoHide,
            "always" => DockMode::Always,
            _ => default,
        }
    }
}

fn parse_bool(value: &str) -> bool {
    matches!(value, "true" | "on" | "yes" | "1")
}

impl Default for Config {
    fn default() -> Self {
        Self {
            bar_opacity: 60,
            bar_blur: true,
            dock_enabled: true,
            dock_mode: DockMode::Smart,
            dock_start: true,
            bar_mode: DockMode::Always,
            tray_enabled: true,
            bar_height: DEFAULT_BAR_HEIGHT,
            dock_icon_size: DEFAULT_DOCK_ICON_SIZE,
        }
    }
}

fn path() -> std::path::PathBuf {
    crate::storage::data_dir().join("config.ini")
}

impl Config {
    pub fn load() -> Self {
        Self::load_checked().unwrap_or_default()
    }

    /// None when config.ini exists but can't be read (locked, bad encoding),
    /// so callers don't save defaults over the user's settings.
    pub fn load_checked() -> Option<Self> {
        match fs::read_to_string(path()) {
            Ok(text) => Some(Self::parse(&text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Config::default()),
            Err(e) => {
                crate::log::write(&format!("could not read config.ini: {e}"));
                None
            }
        }
    }

    fn parse(text: &str) -> Self {
        let mut c = Config::default();
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim().to_ascii_lowercase();
            let value = value.as_str();
            match key.trim() {
                "bar_opacity" => {
                    if let Ok(v) = value.trim_end_matches('%').parse::<u32>() {
                        c.bar_opacity = v.min(100);
                    }
                }
                "bar_blur" => c.bar_blur = parse_bool(value),
                "dock_enabled" => c.dock_enabled = parse_bool(value),
                "dock_start" => c.dock_start = parse_bool(value),
                "tray_enabled" => c.tray_enabled = parse_bool(value),
                "bar_mode" => c.bar_mode = DockMode::parse(value, DockMode::Always),
                "dock_mode" => c.dock_mode = DockMode::parse(value, DockMode::Smart),
                "bar_height" => c.bar_height = parse_size(value, &BAR_HEIGHTS).unwrap_or(c.bar_height),
                "dock_icon_size" => c.dock_icon_size = parse_size(value, &DOCK_ICON_SIZES).unwrap_or(c.dock_icon_size),
                _ => {}
            }
        }
        c
    }

    /// Load the saved settings, change them, save, and return the result.
    /// Used instead of saving a stale copy, so the bar and the dock never
    /// overwrite each other's settings.
    /// Callers keep their own copy up to date; an unreadable file is left as
    /// it is rather than overwritten with defaults.
    pub fn update(change: impl FnOnce(&mut Config)) {
        let Some(mut c) = Config::load_checked() else { return };
        change(&mut c);
        c.save();
    }

    pub fn save(&self) {
        if let Err(e) = crate::storage::save_file(&path(), &self.to_text()) {
            crate::log::write(&format!("could not save config: {e}"));
        }
    }

    fn to_text(self) -> String {
        format!(
            "# betterUI settings (also changeable in the settings flyout or by right-clicking the bar)\n\
             # bar_opacity: 0-100, how solid the bar background is\n\
             bar_opacity = {}\n\
             # bar_blur: true/false, blur what is behind the bar\n\
             bar_blur = {}\n\
             # dock_enabled: true/false\n\
             dock_enabled = {}\n\
             # dock_mode: smart (hide when a window covers it), autohide, always\n\
             dock_mode = {}\n\
             # dock_start: true/false, a Start button at the left end of the dock\n\
             dock_start = {}\n\
             # bar_mode: always (keeps its strip), autohide, smart (hide when a window covers it)\n\
             bar_mode = {}\n\
             # tray_enabled: true/false, show the system tray dropdown on the bar\n\
             tray_enabled = {}\n\
             # bar_height: {}-{}, the bar's height in pixels at 100% display scale (default {})\n\
             bar_height = {}\n\
             # dock_icon_size: {}-{}, the dock's icon size in pixels at 100% display scale (default {})\n\
             dock_icon_size = {}\n",
            self.bar_opacity,
            self.bar_blur,
            self.dock_enabled,
            self.dock_mode.as_str(),
            self.dock_start,
            self.bar_mode.as_str(),
            self.tray_enabled,
            BAR_HEIGHTS.start(),
            BAR_HEIGHTS.end(),
            DEFAULT_BAR_HEIGHT,
            self.bar_height,
            DOCK_ICON_SIZES.start(),
            DOCK_ICON_SIZES.end(),
            DEFAULT_DOCK_ICON_SIZE,
            self.dock_icon_size
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_survives_save_and_load() {
        // Every field differs from the default, so a key that save() writes
        // but parse() misses (or misspells) fails here.
        let c = Config {
            bar_opacity: 35,
            bar_blur: false,
            dock_enabled: false,
            dock_mode: DockMode::AutoHide,
            dock_start: false,
            bar_mode: DockMode::Smart,
            tray_enabled: false,
            bar_height: 40,
            dock_icon_size: 48,
        };
        assert_eq!(Config::parse(&c.to_text()), c);
        let other = Config { dock_mode: DockMode::Always, bar_mode: DockMode::AutoHide, ..c };
        assert_eq!(Config::parse(&other.to_text()), other);
    }

    #[test]
    fn sizes_are_kept_in_range() {
        let c = Config::parse("bar_height = 0\ndock_icon_size = 4000\n");
        assert_eq!((c.bar_height, c.dock_icon_size), (*BAR_HEIGHTS.start(), *DOCK_ICON_SIZES.end()));
        // "px" is allowed; anything that isn't a number keeps the default.
        let c = Config::parse("bar_height = 36px\ndock_icon_size = -5\n");
        assert_eq!((c.bar_height, c.dock_icon_size), (36, DEFAULT_DOCK_ICON_SIZE));
        assert!(BAR_HEIGHTS.contains(&DEFAULT_BAR_HEIGHT) && DOCK_ICON_SIZES.contains(&DEFAULT_DOCK_ICON_SIZE));
    }

    #[test]
    fn hand_edited_values_can_be_in_any_case() {
        let c = Config::parse("bar_blur = True\ndock_enabled = OFF\ndock_mode = AutoHide\nbar_height = 36PX\n");
        assert_eq!((c.bar_blur, c.dock_enabled, c.dock_mode, c.bar_height), (true, false, DockMode::AutoHide, 36));
    }
}
