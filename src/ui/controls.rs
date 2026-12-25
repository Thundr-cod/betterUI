// Building blocks for betterUI's flyouts and larger windows (the settings flyout now,
// the Start menu later): a list of shapes and text that the same layout both
// measures and paints, plus the controls drawn from it. Every control only
// adds items and returns where it ended up, so the window does its own
// hit-testing. Sizes are logical pixels times `s`, the DPI scale.

use windows::core::Result;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;

use crate::ui::render::{Color, Frame, Gfx, Text};
use crate::ui::{DIM, FAINT, FG, HOVER, R};

pub enum Item {
    Rect(R, f32, Color),
    /// Rectangle, corner radius, stroke width, colour.
    Outline(R, f32, f32, Color),
    Circle(f32, f32, f32, Color),
    Text(Text, f32, f32, Color),
    /// Draw only inside this rectangle until the next `Unclip`.
    Clip(R),
    Unclip,
}

pub fn draw(frame: &Frame, items: &[Item]) {
    for item in items {
        match item {
            Item::Rect(r, radius, c) => frame.round_rect(r.x, r.y, r.w, r.h, *radius, *c),
            Item::Outline(r, radius, stroke, c) => frame.round_rect_outline(*r, *radius, *stroke, *c),
            Item::Circle(x, y, radius, c) => frame.circle(*x, *y, *radius, *c),
            Item::Text(t, x, y, c) => frame.text(t, *x, *y, *c),
            Item::Clip(r) => frame.clip(*r),
            Item::Unclip => frame.unclip(),
        }
    }
}

/// The betterUI logo, `size` pixels square, top-left at (`x`, `y`): the same
/// shapes and colours as assets/betterui.svg (a 96-unit grid). The U is the
/// bottom of a thick rounded outline, clipped below the gap under the bar.
pub fn logo(items: &mut Vec<Item>, x: f32, y: f32, size: f32) {
    const U: Color = Color(0x63 as f32 / 255.0, 0x66 as f32 / 255.0, 0xf1 as f32 / 255.0, 1.0);
    const BAR: Color = Color(0xc7 as f32 / 255.0, 0xc9 as f32 / 255.0, 0xfb as f32 / 255.0, 1.0);
    let k = size / 96.0;
    let p = |v: f32| v * k;
    items.push(Item::Clip(R::new(x, y + p(26.0), size, p(70.0))));
    // Its top edge sits above the clip, so only the sides and bottom show.
    items.push(Item::Outline(R::new(x + p(12.0), y - p(40.0), p(72.0), p(130.0)), p(31.0), p(15.5), U));
    items.push(Item::Unclip);
    items.push(Item::Rect(R::new(x + p(12.0), y + p(6.0), p(72.0), p(12.0)), p(6.0), BAR));
}

/// A strip of tabs filling `area`: (tab, label) each, with `current` selected
/// and `hovered` under the mouse. Returns where each tab is.
pub fn tabs<T: Copy + PartialEq>(
    items: &mut Vec<Item>,
    (gfx, font): (&Gfx, &IDWriteTextFormat),
    area: R,
    s: f32,
    tabs: &[(T, &str)],
    current: T,
    hovered: Option<T>,
) -> Result<Vec<(R, T)>> {
    items.push(Item::Rect(area, 8.0 * s, FAINT));
    let w = area.w / tabs.len() as f32;
    let mut places = Vec::with_capacity(tabs.len());
    for (i, &(tab, label)) in tabs.iter().enumerate() {
        let r = R::new(area.x + w * i as f32, area.y, w, area.h);
        let active = tab == current;
        if active || hovered == Some(tab) {
            let fill = if active { HOVER } else { FAINT };
            items.push(Item::Rect(R::new(r.x + 3.0 * s, r.y + 3.0 * s, r.w - 6.0 * s, r.h - 6.0 * s), 6.0 * s, fill));
        }
        let t = gfx.text_fit(label, font, r.w - 8.0 * s, r.h)?;
        let x = r.x + (r.w - t.width) / 2.0;
        items.push(Item::Text(t, x, r.y, if active { FG } else { DIM }));
        places.push((r, tab));
    }
    Ok(places)
}

/// Colours for a control: the accent for "on", and whether it can be used.
#[derive(Clone, Copy)]
pub struct Look {
    pub accent: Color,
    pub hovered: bool,
    pub enabled: bool,
}

const RING: Color = Color(1.0, 1.0, 1.0, 0.62);
const KNOB_DARK: Color = Color(0.0, 0.0, 0.0, 0.88);
const HOVER_FILL: Color = Color(1.0, 1.0, 1.0, 0.06);
const DISABLED: Color = Color(1.0, 1.0, 1.0, 0.25);

/// Width and height of an on/off switch.
pub fn switch_size(s: f32) -> (f32, f32) {
    (40.0 * s, 20.0 * s)
}

/// An on/off switch (Windows 11 style) with its top-left at (x, y).
pub fn switch(items: &mut Vec<Item>, x: f32, y: f32, s: f32, on: bool, look: Look) -> R {
    let (w, h) = switch_size(s);
    let r = R::new(x, y, w, h);
    let radius = h / 2.0;
    if !look.enabled {
        items.push(Item::Outline(r, radius, s, DISABLED));
        let cx = if on { x + w - radius } else { x + radius };
        items.push(Item::Circle(cx, y + radius, 5.0 * s, DISABLED));
    } else if on {
        let fill = if look.hovered { lighten(look.accent, 0.1) } else { look.accent };
        items.push(Item::Rect(r, radius, fill));
        let knob = if look.hovered { 7.0 } else { 6.0 } * s;
        items.push(Item::Circle(x + w - radius, y + radius, knob, KNOB_DARK));
    } else {
        if look.hovered {
            items.push(Item::Rect(r, radius, HOVER_FILL));
        }
        items.push(Item::Outline(r, radius, s, RING));
        let knob = if look.hovered { 6.0 } else { 5.0 } * s;
        items.push(Item::Circle(x + radius, y + radius, knob, Color(1.0, 1.0, 1.0, 0.8)));
    }
    r
}

/// A round choice button (one of several), centred on (cx, cy).
pub fn radio(items: &mut Vec<Item>, cx: f32, cy: f32, s: f32, selected: bool, look: Look) {
    let radius = 10.0 * s;
    let r = R::new(cx - radius, cy - radius, radius * 2.0, radius * 2.0);
    if !look.enabled {
        items.push(Item::Outline(r, radius, s, DISABLED));
        if selected {
            items.push(Item::Circle(cx, cy, 4.0 * s, DISABLED));
        }
    } else if selected {
        items.push(Item::Circle(cx, cy, radius, look.accent));
        let dot = if look.hovered { 5.0 } else { 4.0 } * s;
        items.push(Item::Circle(cx, cy, dot, KNOB_DARK));
    } else {
        if look.hovered {
            items.push(Item::Circle(cx, cy, radius, HOVER_FILL));
        }
        items.push(Item::Outline(r, radius, s, RING));
    }
}

/// Where a slider ended up: the area that grabs it and its track.
#[derive(Clone, Copy, Default, Debug)]
pub struct SliderPlace {
    pub hit: R,
    pub track_x: f32,
    pub track_w: f32,
}

impl SliderPlace {
    /// The 0..1 value with the mouse at `x`.
    pub fn value_at(&self, x: f32) -> f32 {
        if self.track_w <= 0.0 {
            return 0.0;
        }
        ((x - self.track_x) / self.track_w).clamp(0.0, 1.0)
    }
}

/// A horizontal slider `w` wide, centred vertically on `cy`, at value 0..1.
pub fn slider(items: &mut Vec<Item>, x: f32, cy: f32, w: f32, s: f32, value: f32, look: Look) -> SliderPlace {
    let v = value.clamp(0.0, 1.0);
    let fill = if look.enabled { look.accent } else { DISABLED };
    items.push(Item::Rect(R::new(x, cy - 2.0 * s, w, 4.0 * s), 2.0 * s, Color(1.0, 1.0, 1.0, 0.3)));
    if v > 0.0 {
        items.push(Item::Rect(R::new(x, cy - 2.0 * s, w * v, 4.0 * s), 2.0 * s, fill));
    }
    let knob_x = x + w * v;
    items.push(Item::Circle(knob_x, cy, 10.0 * s, Color(0.27, 0.27, 0.30, 1.0)));
    let dot = if look.hovered && look.enabled { 7.0 } else { 5.0 } * s;
    items.push(Item::Circle(knob_x, cy, dot, fill));
    SliderPlace { hit: R::new(x - 10.0 * s, cy - 14.0 * s, w + 20.0 * s, 28.0 * s), track_x: x, track_w: w }
}

/// A button with a text label, `r` big.
pub fn button(items: &mut Vec<Item>, r: R, label: Text, s: f32, look: Look) {
    let bg = if look.hovered { Color(1.0, 1.0, 1.0, 0.09) } else { Color(1.0, 1.0, 1.0, 0.06) };
    items.push(Item::Rect(r, 4.0 * s, bg));
    items.push(Item::Outline(r, 4.0 * s, s, Color(1.0, 1.0, 1.0, 0.08)));
    let x = r.x + (r.w - label.width) / 2.0;
    items.push(Item::Text(label, x, r.y, Color(1.0, 1.0, 1.0, 0.92)));
}

/// How far a view of `view` pixels has scrolled through `content` pixels.
#[derive(Clone, Copy, Default, Debug)]
pub struct Scroll {
    pub offset: f32,
    pub content: f32,
    pub view: f32,
}

impl Scroll {
    pub fn max(&self) -> f32 {
        (self.content - self.view).max(0.0)
    }

    /// Move by `delta` pixels (positive = down). True if it moved.
    pub fn by(&mut self, delta: f32) -> bool {
        self.to(self.offset + delta)
    }

    pub fn to(&mut self, offset: f32) -> bool {
        let new = offset.clamp(0.0, self.max()).round();
        let moved = new != self.offset;
        self.offset = new;
        moved
    }

    /// The scrollbar thumb along a track from `y` to `y + h` at `x`, if the
    /// content doesn't fit.
    pub fn thumb(&self, x: f32, y: f32, h: f32, s: f32) -> Option<R> {
        if self.max() <= 0.0 || self.content <= 0.0 {
            return None;
        }
        let thumb_h = (h * self.view / self.content).max(40.0 * s).min(h);
        let top = y + (h - thumb_h) * self.offset / self.max();
        Some(R::new(x, top, 6.0 * s, thumb_h))
    }

    /// The offset for the thumb dragged `dy` pixels from where it was at `start`.
    pub fn drag_thumb(&mut self, start: f32, dy: f32, track_h: f32, thumb_h: f32) -> bool {
        let room = track_h - thumb_h;
        if room <= 0.0 {
            return false;
        }
        self.to(start + dy * self.max() / room)
    }
}

/// The thumb itself: thin until the mouse is on it, as in Windows 11.
pub fn scrollbar(items: &mut Vec<Item>, thumb: R, s: f32, active: bool) {
    let w = if active { 6.0 } else { 3.0 } * s;
    let r = R::new(thumb.x + thumb.w - w, thumb.y, w, thumb.h);
    let c = Color(1.0, 1.0, 1.0, if active { 0.55 } else { 0.35 });
    items.push(Item::Rect(r, w / 2.0, c));
}

fn lighten(c: Color, k: f32) -> Color {
    Color(c.0 + (1.0 - c.0) * k, c.1 + (1.0 - c.1) * k, c.2 + (1.0 - c.2) * k, c.3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_stays_in_range() {
        let mut sc = Scroll { offset: 0.0, content: 1000.0, view: 400.0 };
        assert!(!sc.by(-50.0));
        assert!(sc.by(250.0));
        assert_eq!(sc.offset, 250.0);
        sc.by(10_000.0);
        assert_eq!(sc.offset, 600.0);
        // The window grew taller than the content: back to the top.
        sc.view = 1200.0;
        sc.to(sc.offset);
        assert_eq!(sc.offset, 0.0);
        assert!(sc.thumb(0.0, 0.0, 1200.0, 1.0).is_none());
    }

    #[test]
    fn thumb_drag_reaches_both_ends() {
        let mut sc = Scroll { offset: 0.0, content: 2000.0, view: 500.0 };
        let t = sc.thumb(0.0, 0.0, 500.0, 1.0).unwrap();
        assert_eq!(t.h, 125.0);
        sc.drag_thumb(0.0, 375.0, 500.0, t.h);
        assert_eq!(sc.offset, 1500.0);
        sc.drag_thumb(1500.0, -1000.0, 500.0, t.h);
        assert_eq!(sc.offset, 0.0);
    }

    #[test]
    fn slider_value_is_clamped() {
        let p = SliderPlace { hit: R::default(), track_x: 100.0, track_w: 200.0 };
        assert_eq!(p.value_at(50.0), 0.0);
        assert_eq!(p.value_at(200.0), 0.5);
        assert_eq!(p.value_at(400.0), 1.0);
    }
}
