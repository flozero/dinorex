//! The parts of a window that take what is carried.

use super::drag;
use gpui::{
    Context, Entity, IntoElement, MouseMoveEvent, Pixels, Point, Size, Window, canvas, prelude::*,
};

/// A view that says what a release would do in it.
pub trait Zone: Sized + 'static {
    /// The pointer is there, from the corner of the zone. It calls `Workspace::aim`.
    fn aim(&mut self, at: Point<Pixels>, size: Size<Pixels>, cx: &mut Context<Self>);

    /// Scrolls while the pointer stays near an end. True when it has scrolled.
    fn scroll_near(&mut self, _: Point<Pixels>, _: Size<Pixels>) -> bool {
        false
    }
}

/// Goes over the view, as large as the zone.
pub fn zone<V: Zone>(view: &Entity<V>) -> impl IntoElement + Styled + use<V> {
    let view = view.clone();
    canvas(
        |_, _, _| (),
        move |bounds, (), window: &mut Window, cx| {
            let id = window.window_handle().window_id();
            if drag(cx).read(cx).carried().is_none() {
                return;
            }
            let pointer = drag(cx).read(cx).pointer_in(id);
            if let Some(at) = pointer.filter(|at| bounds.contains(at)) {
                let view = view.clone();
                window.on_next_frame(move |_, cx| {
                    // Nothing scrolls any more once it is released.
                    if drag(cx).read(cx).pointer_in(id).is_none() {
                        return;
                    }
                    let at = at - bounds.origin;
                    view.update(cx, |view, cx| {
                        if view.scroll_near(at, bounds.size) {
                            view.aim(at, bounds.size, cx);
                            cx.notify();
                        }
                    });
                });
            }
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                // Zones can touch: what is on top is asked first.
                if phase.bubble()
                    && bounds.contains(&event.position)
                    && !drag(cx).read(cx).is_aimed()
                {
                    let at = event.position - bounds.origin;
                    view.update(cx, |view, cx| view.aim(at, bounds.size, cx));
                }
            });
        },
    )
}
