//! Slow clocks for small endless animations. They redraw their view a few times per second
//! instead of at each frame.

use gpui::{App, ElementId, Window};
use std::time::{Duration, Instant};

struct Clock {
    start: Instant,
    waiting: bool,
}

/// The time since `id` was first drawn. The view draws again after `every`.
pub(crate) fn ticks(
    id: impl Into<ElementId>,
    every: Duration,
    window: &mut Window,
    cx: &mut App,
) -> Duration {
    let clock = window.use_keyed_state(id, cx, |_, _| Clock {
        start: Instant::now(),
        waiting: false,
    });
    let elapsed = clock.read(cx).start.elapsed();
    if !clock.read(cx).waiting && !cx.reduce_motion() {
        clock.update(cx, |clock, _| clock.waiting = true);
        let view = window.current_view();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(every).await;
            cx.update(|cx| {
                clock.update(cx, |clock, _| clock.waiting = false);
                cx.notify(view);
            });
        })
        .detach();
    }
    elapsed
}
