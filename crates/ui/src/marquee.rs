//! A message that scrolls when it is too long for its place.

use crate::fading_text;
use crate::ticks::ticks;
use gpui::{App, ElementId, IntoElement, Pixels, RenderOnce, SharedString, Window, px};
use std::time::Duration;

const WAIT: f32 = 1.5;
/// Points per second.
const SPEED: f32 = 34.;

/// The message waits, scrolls to its end, waits, and starts again.
pub fn marquee(id: impl Into<ElementId>, text: impl Into<SharedString>, width: Pixels) -> Marquee {
    Marquee {
        id: id.into(),
        text: text.into(),
        width,
    }
}

#[derive(IntoElement)]
pub struct Marquee {
    id: ElementId,
    text: SharedString,
    width: Pixels,
}

/// How far the message has scrolled, and how long nothing moves from now on.
fn scrolled(seconds: f32, distance: f32) -> (f32, f32) {
    let moving = distance / SPEED;
    let now = seconds % (WAIT + moving + WAIT);
    if now < WAIT {
        (0., WAIT - now)
    } else if now < WAIT + moving {
        ((now - WAIT) * SPEED, 0.)
    } else {
        (distance, WAIT + moving + WAIT - now)
    }
}

impl RenderOnce for Marquee {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = window.text_style();
        let size = style.font_size.to_pixels(window.rem_size());
        let runs = [style.to_run(self.text.len())];
        let line = window
            .text_system()
            .shape_line(self.text.clone(), size, &runs, None);
        let hidden = line.width() - self.width;
        let text = fading_text(self.text);
        if hidden <= px(0.) || cx.reduce_motion() {
            return text;
        }
        // Two clocks: one to know the time, and one to wake up when something moves.
        let start = window.use_keyed_state((self.id.clone(), "start"), cx, |_, _| {
            std::time::Instant::now()
        });
        let elapsed = start.read(cx).elapsed().as_secs_f32();
        let (offset, still) = scrolled(elapsed, hidden.as_f32());
        // One drawing for each pixel: more would cost power and show the same.
        let pixel = 1. / (SPEED * window.scale_factor());
        let next = Duration::from_secs_f32(still.max(pixel));
        ticks((self.id, "wake"), next, window, cx);
        text.scrolled(px(offset))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_scrolls_waits_and_starts_again() {
        let at = |seconds| scrolled(seconds, 68.);
        assert_eq!(at(0.), (0., 1.5));
        assert_eq!(at(2.5), (34., 0.));
        assert_eq!(at(4.), (68., 1.));
        assert_eq!(at(5.5), (0., 1.));
    }
}
