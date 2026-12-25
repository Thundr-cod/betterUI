// Pieces the flyouts lay out: shapes and text collected into a list (so the
// same layout both measures the window and paints it), and the volume-style
// slider row.

use windows::core::Result;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};

use crate::ui::render::{Color, Gfx};
use crate::ui::{R, DIM, FAINT, FG};

pub use crate::ui::controls::{draw, Item};

/// What a flyout lays out, row by row: `y` is where the next row goes. `H` is
/// what the flyout calls the things that can be clicked.
pub struct Rows<'a, H> {
    pub gfx: &'a Gfx,
    pub icon_font: &'a IDWriteTextFormat,
    pub text_font: &'a IDWriteTextFormat,
    pub accent: Color,
    /// DPI scale and window width.
    pub s: f32,
    pub width: f32,
    pub y: f32,
    pub items: Vec<Item>,
    pub hits: Vec<(R, H)>,
}

/// How far the area that grabs a slider reaches past each end of its track.
const GRAB: f32 = 10.0;

impl<H> Rows<'_, H> {
    /// Space left and right of the rows.
    pub fn pad(&self) -> f32 {
        14.0 * self.s
    }

    /// The width of a row.
    pub fn inner(&self) -> f32 {
        self.width - 2.0 * self.pad()
    }

    /// A line of text `h` tall (logical pixels), such as a heading.
    pub fn line(&mut self, text: &str, font: &IDWriteTextFormat, h: f32, color: Color) -> Result<()> {
        let t = self.gfx.text_fit(text, font, self.inner(), h * self.s)?;
        self.items.push(Item::Text(t, self.pad(), self.y, color));
        self.y += (h + 2.0) * self.s;
        Ok(())
    }

    /// [icon button] [=====o-----] [ 42 ], 32 px tall, at `y` (which stays).
    /// `button` is what clicking the icon does, if anything.
    pub fn slider(&mut self, glyph: &str, value: f32, muted: bool, button: Option<H>, track: H) -> Result<()> {
        let (s, y, pad) = (self.s, self.y, self.pad());
        let row_h = 32.0 * s;
        let icon_r = R::new(pad, y, row_h, row_h);
        self.items.push(Item::Rect(icon_r, 6.0 * s, FAINT));
        let icon = self.gfx.text(glyph, self.icon_font, row_h)?;
        let ix = icon_r.x + (icon_r.w - icon.width) / 2.0;
        self.items.push(Item::Text(icon, ix, y, if muted { DIM } else { FG }));

        let pct = self.gfx.text(&format!("{}", (value * 100.0).round() as i32), self.text_font, row_h)?;
        let track_x = icon_r.x + icon_r.w + 14.0 * s;
        let track_w = self.width - pad - 34.0 * s - 10.0 * s - track_x;
        let cy = y + row_h / 2.0;
        let v = value.clamp(0.0, 1.0);
        let fill = if muted { DIM } else { self.accent };
        self.items.push(Item::Rect(R::new(track_x, cy - 2.0 * s, track_w, 4.0 * s), 2.0 * s, Color(1.0, 1.0, 1.0, 0.18)));
        if v > 0.0 {
            self.items.push(Item::Rect(R::new(track_x, cy - 2.0 * s, track_w * v, 4.0 * s), 2.0 * s, fill));
        }
        let knob_x = track_x + track_w * v;
        self.items.push(Item::Circle(knob_x, cy, 8.0 * s, Color(0.27, 0.27, 0.30, 1.0)));
        self.items.push(Item::Circle(knob_x, cy, 4.5 * s, fill));
        let px = self.width - pad - pct.width;
        self.items.push(Item::Text(pct, px, y, DIM));
        self.hits.extend(button.map(|b| (icon_r, b)));
        self.hits.push((R::new(track_x - GRAB * s, y, track_w + 2.0 * GRAB * s, row_h), track));
        Ok(())
    }
}

/// The slider being dragged, if any (it holds the mouse capture until
/// released), and its track: left end and width.
pub struct Sliders<T> {
    dragging: Option<(T, f32, f32)>,
}

impl<T: Copy> Sliders<T> {
    pub fn new() -> Self {
        Self { dragging: None }
    }

    pub fn dragging(&self) -> bool {
        self.dragging.is_some()
    }

    /// Mouse down on a slider, in the area `Rows::slider` made for it: drag
    /// it until `release`.
    pub fn grab(&mut self, hwnd: HWND, id: T, area: R, s: f32) {
        self.dragging = Some((id, area.x + GRAB * s, area.w - 2.0 * GRAB * s));
        unsafe {
            SetCapture(hwnd);
        }
    }

    pub fn release(&mut self) {
        if self.dragging.take().is_some() {
            unsafe {
                let _ = ReleaseCapture();
            }
        }
    }

    /// The slider being dragged and its 0..1 value with the mouse at `x`.
    pub fn drag_value(&self, x: f32) -> Option<(T, f32)> {
        self.dragging.filter(|(_, _, w)| *w > 0.0).map(|(id, left, w)| (id, (x - left) / w))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dragged_slider_follows_the_mouse_along_its_track() {
        // A track from 100 to 300, at 150% scaling.
        let s = 1.5;
        let area = R::new(100.0 - GRAB * s, 0.0, 200.0 + 2.0 * GRAB * s, 48.0);
        let mut sliders = Sliders::new();
        assert_eq!(sliders.drag_value(150.0), None);
        sliders.grab(HWND::default(), 'v', area, s);
        assert_eq!(sliders.drag_value(100.0), Some(('v', 0.0)));
        assert_eq!(sliders.drag_value(150.0), Some(('v', 0.25)));
        assert_eq!(sliders.drag_value(300.0), Some(('v', 1.0)));
        sliders.release();
        assert_eq!(sliders.drag_value(150.0), None);
    }
}
