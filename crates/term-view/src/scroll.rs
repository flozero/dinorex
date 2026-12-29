//! Scrolling that glides, and the scrollbar.

use std::time::{Duration, Instant};

use dinorex_term::Scroll;
use gpui::{Bounds, Pixels, Size, point, px, size};

/// How fast a wheel step gets to its end: 95% in three times this.
const WHEEL: f64 = 0.045;
/// How fast a touchpad scroll slows down after the fingers leave.
const FRICTION: f64 = 0.325;
/// In rows for each second. Slower than this is not a throw, or is its end.
const SLOWEST: f64 = 2.0;
/// The fingers stopped before they left, if nothing moved for this long.
const STILL: Duration = Duration::from_millis(60);

/// What is left of a scroll, in rows. Up is negative.
#[derive(Default)]
pub struct Glide {
    left: f64,
    speed: f64,
    thrown: bool,
    last_touch: Option<Instant>,
    last_step: Option<Instant>,
}

impl Glide {
    /// A step of the wheel, to spread over some frames.
    pub fn wheel(&mut self, rows: f64) {
        // The other way: forget what is left.
        if self.left * rows < 0.0 {
            self.left = 0.0;
        }
        self.left += rows;
        self.thrown = false;
    }

    /// The fingers moved. They already moved the view: this only measures their speed.
    pub fn touch(&mut self, rows: f64, now: Instant) {
        let before = self.last_touch.replace(now);
        self.left = 0.0;
        self.thrown = false;
        let Some(before) = before.filter(|before| now - *before < STILL) else {
            self.speed = 0.0;
            return;
        };
        let seconds = (now - before).as_secs_f64().max(0.001);
        // The average of the last moves, since touchpads are not regular.
        self.speed = self.speed * 0.6 + rows / seconds * 0.4;
    }

    /// The fingers left the touchpad.
    pub fn throw(&mut self, now: Instant) {
        let recent = self.last_touch.is_some_and(|last| now - last < STILL);
        self.thrown = recent && self.speed.abs() > SLOWEST;
        self.last_touch = None;
    }

    pub fn stop(&mut self) {
        *self = Self::default();
    }

    pub fn is_moving(&self) -> bool {
        self.left != 0.0 || self.thrown
    }

    /// The rows to scroll for the next frame.
    pub fn step(&mut self, now: Instant) -> f64 {
        let before = self.last_step.replace(now);
        // The first step lasts one frame.
        let seconds = before.map_or(1.0 / 120.0, |before| (now - before).as_secs_f64().min(0.05));
        let mut rows = 0.0;
        if self.left != 0.0 {
            rows = self.left * (1.0 - (-seconds / WHEEL).exp());
            self.left -= rows;
            if self.left.abs() < 0.02 {
                rows += self.left;
                self.left = 0.0;
            }
        }
        if self.thrown {
            rows += self.speed * seconds;
            self.speed *= (-seconds / FRICTION).exp();
            self.thrown = self.speed.abs() > SLOWEST;
        }
        if !self.is_moving() {
            self.last_step = None;
        }
        rows
    }
}

const SHOWN: Duration = Duration::from_millis(800);
const FADE: Duration = Duration::from_millis(250);
const SHORTEST: Pixels = px(24.0);

/// The bar over the right side: there while the user scrolls, then it fades.
#[derive(Default)]
pub struct Scrollbar {
    moved: Option<Instant>,
    /// Where the pointer holds the bar, from its top.
    pub held: Option<Pixels>,
    /// The size of the window in the last drawing.
    window: Option<Size<Pixels>>,
}

impl Scrollbar {
    /// The bar also shows while the user resizes the window.
    pub fn window_changed(&mut self, window: Size<Pixels>) -> bool {
        let before = self.window.replace(window);
        before.is_some_and(|before| before != window)
    }

    pub fn show(&mut self, now: Instant) {
        self.moved = Some(now);
    }

    /// When it must start to fade.
    pub fn delay(&self, now: Instant) -> Duration {
        let shown = self.moved.map_or(SHOWN, |moved| now - moved);
        SHOWN.saturating_sub(shown)
    }

    pub fn opacity(&self, now: Instant) -> f32 {
        if self.held.is_some() {
            return 1.0;
        }
        let Some(moved) = self.moved else {
            return 0.0;
        };
        let fading = (now - moved).saturating_sub(SHOWN);
        (1.0 - fading.as_secs_f32() / FADE.as_secs_f32()).max(0.0)
    }

    pub fn is_fading(&self, now: Instant) -> bool {
        let opacity = self.opacity(now);
        opacity > 0.0 && opacity < 1.0
    }
}

/// The place of the bar in the pane. `None` when there is nothing to scroll.
pub fn thumb(pane: Bounds<Pixels>, scroll: Scroll) -> Option<Bounds<Pixels>> {
    let hidden = scroll.total.saturating_sub(scroll.visible) as f64;
    if hidden == 0.0 {
        return None;
    }
    let (width, margin) = (px(6.0), px(3.0));
    let track = pane.size.height - margin * 2.0;
    let share = scroll.visible as f64 / scroll.total as f64;
    let length = (track * share as f32).max(SHORTEST).min(track);
    let top = (track - length) * (scroll.top / hidden) as f32;
    Some(Bounds {
        origin: point(pane.right() - width - margin, pane.top() + margin + top),
        size: size(width, length),
    })
}

/// The rows above the view when the top of the bar is dragged to `top`.
pub fn row_at(pane: Bounds<Pixels>, thumb: Bounds<Pixels>, top: Pixels, scroll: Scroll) -> f64 {
    let margin = px(3.0);
    let free = pane.size.height - margin * 2.0 - thumb.size.height;
    let hidden = scroll.total.saturating_sub(scroll.visible) as f64;
    if free <= px(0.0) {
        return 0.0;
    }
    let part = (top - pane.top() - margin) / free;
    (f64::from(part) * hidden).clamp(0.0, hidden)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Duration = Duration::from_millis(8);

    fn run(glide: &mut Glide, mut now: Instant) -> f64 {
        let mut total = 0.0;
        while glide.is_moving() {
            now += FRAME;
            total += glide.step(now);
        }
        total
    }

    #[test]
    fn a_wheel_step_ends_where_it_should() {
        let mut glide = Glide::default();
        glide.wheel(3.0);
        glide.wheel(3.0);
        assert!((run(&mut glide, Instant::now()) - 6.0).abs() < 1e-9);
    }

    #[test]
    fn the_other_way_forgets_the_rest() {
        let mut glide = Glide::default();
        glide.wheel(-30.0);
        glide.wheel(3.0);
        assert!((run(&mut glide, Instant::now()) - 3.0).abs() < 1e-9);
    }

    #[test]
    fn a_throw_goes_on_and_a_rest_does_not() {
        let mut now = Instant::now();
        let mut glide = Glide::default();
        for _ in 0..10 {
            now += FRAME;
            glide.touch(1.0, now);
        }
        glide.throw(now);
        assert!(run(&mut glide, now) > 10.0);

        glide.touch(1.0, now);
        glide.touch(1.0, now + FRAME);
        glide.throw(now + Duration::from_millis(200));
        assert!(!glide.is_moving());
    }

    fn pane() -> Bounds<Pixels> {
        Bounds {
            origin: point(px(0.0), px(100.0)),
            size: size(px(400.0), px(306.0)),
        }
    }

    #[test]
    fn the_bar_follows_the_view_and_the_view_the_bar() {
        let mut scroll = Scroll {
            total: 1000,
            top: 0.0,
            visible: 100,
        };
        assert_eq!(thumb(pane(), scroll).unwrap().top(), px(103.0));
        scroll.top = 900.0;
        let bar = thumb(pane(), scroll).unwrap();
        assert_eq!(bar.bottom(), px(403.0));
        assert_eq!(row_at(pane(), bar, bar.top(), scroll), 900.0);
        assert_eq!(row_at(pane(), bar, px(-50.0), scroll), 0.0);
    }

    #[test]
    fn no_bar_without_scrollback() {
        let scroll = Scroll {
            total: 24,
            top: 0.0,
            visible: 24,
        };
        assert!(thumb(pane(), scroll).is_none());
    }
}
