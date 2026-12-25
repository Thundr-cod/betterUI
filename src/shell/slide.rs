// Sliding the bar or the dock in and out of view (their auto-hide modes).
//
// The window polls where the mouse is and tells the slide whether it should
// be visible. Hiding waits a few polls, so moving the mouse briefly away
// doesn't make it flicker; showing is immediate. The slide then eases the
// window's offset towards its target, one step per screen refresh.
//
// Frames are paced by a small thread that waits on DwmFlush (which returns
// when the desktop compositor shows its next frame) and then posts the
// window a WM_TIMER with the slide's timer id. A plain SetTimer fires on
// Windows' ~15.6 ms timer tick, which drifts against the screen's refresh, so
// some frames were shown twice and others skipped; it also capped the slide
// near 64 fps on high-refresh monitors. The thread exists only while a slide
// is moving. The easing is time-based, so the slide takes the same time at
// 60, 120 or 144 Hz.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, ShowWindow, SW_HIDE, SW_SHOWNA, WM_TIMER};

/// Polls (100 ms each) to wait before hiding.
const HIDE_DELAY_POLLS: u32 = 4;
/// The easing below closes 35% of the remaining distance per this much time
/// (the old fixed timer frame).
const EASE_FRAME_MS: f32 = 15.6;
const EASE_PER_FRAME: f32 = 0.35;
/// Longest time one step may cover, so a stalled frame doesn't jump the slide.
const MAX_STEP: Duration = Duration::from_millis(50);
/// Used when DwmFlush fails or returns at once (no compositor frame to wait
/// for, e.g. while the screen is off), so the thread never spins.
const FALLBACK_FRAME: Duration = Duration::from_millis(16);

/// Shared between the window's thread and the pacing thread.
struct Pacer {
    /// The id of the pacing thread that should be running; changed to stop it.
    run: AtomicU64,
    /// A frame message is queued and not yet handled: don't queue another.
    pending: AtomicBool,
}

pub struct Slide {
    hwnd: HWND,
    timer: usize,
    /// 0 when shown; the window's offset from its shown position otherwise.
    pub offset: f32,
    hidden: bool,
    waiting: u32,
    animating: bool,
    last_step: Instant,
    pacer: Arc<Pacer>,
}

impl Slide {
    /// `timer` is the id the frame messages carry (as WM_TIMER's wParam):
    /// call `step` when one arrives.
    pub fn new(hwnd: HWND, timer: usize) -> Self {
        Self {
            hwnd,
            timer,
            offset: 0.0,
            hidden: false,
            waiting: 0,
            animating: false,
            last_step: Instant::now(),
            pacer: Arc::new(Pacer { run: AtomicU64::new(0), pending: AtomicBool::new(false) }),
        }
    }

    /// Is any of the window on screen? `hidden_offset` is its offset when
    /// fully hidden.
    pub fn shown(&self, hidden_offset: f32) -> bool {
        (self.offset - hidden_offset).abs() > 1.0
    }

    /// The result of a poll: should the window be visible now?
    pub fn want_visible(&mut self, visible: bool) {
        // A frame message that came while the window was busy (its right-click
        // menu open) was dropped. Let the pacer post again, or the slide would
        // stay stuck half way.
        self.pacer.pending.store(false, Ordering::Release);
        if visible {
            self.waiting = 0;
            self.set_hidden(false);
        } else {
            self.waiting += 1;
            if self.waiting >= HIDE_DELAY_POLLS {
                self.set_hidden(true);
            }
        }
    }

    fn set_hidden(&mut self, hidden: bool) {
        if hidden == self.hidden {
            return;
        }
        self.hidden = hidden;
        if !hidden {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNA);
            }
        }
        if !self.animating {
            self.animating = true;
            self.last_step = Instant::now();
            self.start_pacer();
        }
    }

    /// One animation frame. The caller then moves the window by `offset`.
    pub fn step(&mut self, hidden_offset: f32) {
        self.pacer.pending.store(false, Ordering::Release);
        if !self.animating {
            // A frame message queued just before the slide finished.
            return;
        }
        let now = Instant::now();
        let dt = now.duration_since(self.last_step).min(MAX_STEP);
        self.last_step = now;

        let target = if self.hidden { hidden_offset } else { 0.0 };
        let diff = target - self.offset;
        if diff.abs() < 1.0 {
            self.offset = target;
            self.animating = false;
            self.stop_pacer();
            if self.hidden {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
            }
        } else {
            let frames = dt.as_secs_f32() * 1000.0 / EASE_FRAME_MS;
            let eased = 1.0 - (1.0 - EASE_PER_FRAME).powf(frames);
            self.offset += diff * eased;
        }
    }

    /// Go straight to hidden or shown, without animating.
    pub fn jump(&mut self, hidden: bool, hidden_offset: f32) {
        self.hidden = hidden;
        self.waiting = 0;
        self.offset = if hidden { hidden_offset } else { 0.0 };
        self.animating = false;
        self.stop_pacer();
    }

    /// The window changed size: keep a fully hidden window fully hidden
    /// (a taller one would otherwise peek out at the screen edge).
    pub fn resized(&mut self, hidden_offset: f32) {
        if self.hidden && !self.animating {
            self.offset = hidden_offset;
        }
    }

    fn start_pacer(&self) {
        let id = self.pacer.run.fetch_add(1, Ordering::AcqRel) + 1;
        self.pacer.pending.store(false, Ordering::Release);
        let pacer = Arc::clone(&self.pacer);
        // HWND holds a raw pointer, which isn't Send; pass its value.
        let hwnd = self.hwnd.0 as isize;
        let timer = self.timer;
        let spawned = std::thread::Builder::new().name("slide-pacer".into()).spawn(move || {
            let hwnd = HWND(hwnd as *mut _);
            while pacer.run.load(Ordering::Acquire) == id {
                let started = Instant::now();
                if unsafe { DwmFlush() }.is_err() || started.elapsed() < Duration::from_millis(1) {
                    std::thread::sleep(FALLBACK_FRAME);
                }
                if pacer.run.load(Ordering::Acquire) != id {
                    break;
                }
                // Skip this frame if the last one hasn't been handled yet.
                if !pacer.pending.swap(true, Ordering::AcqRel) {
                    let posted = unsafe { PostMessageW(hwnd, WM_TIMER, WPARAM(timer), LPARAM(0)) };
                    if posted.is_err() {
                        // The window is gone.
                        break;
                    }
                }
            }
        });
        if let Err(e) = spawned {
            crate::log::write(&format!("slide: could not start the frame thread: {e}"));
        }
    }

    fn stop_pacer(&self) {
        self.pacer.run.fetch_add(1, Ordering::AcqRel);
    }
}

impl Drop for Slide {
    fn drop(&mut self) {
        self.stop_pacer();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame message that arrives while the window is busy (its right-click
    /// menu is open) is dropped, so `step` never clears `pending`.
    #[test]
    fn a_lost_frame_message_does_not_stop_the_slide_for_good() {
        let mut slide = Slide::new(HWND::default(), 1);
        slide.pacer.pending.store(true, Ordering::Release);
        slide.want_visible(true);
        assert!(!slide.pacer.pending.load(Ordering::Acquire));
    }

    #[test]
    fn jumping_ends_a_slide_that_is_under_way() {
        let mut slide = Slide::new(HWND::default(), 1);
        slide.animating = true;
        let run = slide.pacer.run.load(Ordering::Acquire);
        slide.jump(false, -34.0);
        assert!(!slide.animating);
        assert_ne!(slide.pacer.run.load(Ordering::Acquire), run);
    }
}
