//! The small jumps of an icon whose program needs the user.

use crate::ticks::ticks;
use crate::{AnimationStyle, Settings};
use gpui::{App, ElementId, Pixels, Window, px};
use std::time::{Duration, Instant};

/// Two jumps, then a rest.
const JUMP: f32 = 0.32;
const JUMPS: f32 = 2.;
const PERIOD: f32 = 2.4;
const HEIGHT: f32 = 3.;
const FRAME: Duration = Duration::from_millis(33);

/// How high the icon is, and how long nothing moves from now on.
fn height(seconds: f32) -> (f32, f32) {
    let now = seconds % PERIOD;
    if now >= JUMP * JUMPS {
        return (0., PERIOD - now);
    }
    let share = now % JUMP / JUMP;
    (HEIGHT * 4. * share * (1. - share), 0.)
}

/// How high to draw the icon now. The view draws again when that changes.
pub fn hop(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> Pixels {
    if cx.reduce_motion() || Settings::get(cx).animation == AnimationStyle::Off {
        return px(0.);
    }
    let id = id.into();
    let start = window.use_keyed_state((id.clone(), "start"), cx, |_, _| Instant::now());
    let (height, still) = height(start.read(cx).elapsed().as_secs_f32());
    let next = Duration::from_secs_f32(still).max(FRAME);
    ticks((id, "wake"), next, window, cx);
    px(height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jumps_twice_and_rests() {
        assert_eq!(height(JUMP / 2.), (HEIGHT, 0.));
        assert_eq!(height(JUMP * 1.5).0, HEIGHT);
        let (rest, still) = height(1.);
        assert_eq!(rest, 0.);
        assert!((still - 1.4).abs() < 0.001);
        assert!(height(PERIOD + JUMP / 2.).0 > 2.9);
    }
}
