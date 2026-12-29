//! What each window does during a drag: it follows the pointer, draws the chip, and lands what is
//! released in it.

use super::{Drag, Phase, chip, drag};
use crate::hosts::{self, HostId};
use crate::window_frame::content_bounds;
use crate::workspace::Workspace;
use dinorex_ui::{Metrics, Motion, Settings};
use gpui::{
    AnyElement, App, Bounds, CursorStyle, Entity, FileDropEvent, Hitbox, HitboxBehavior,
    MouseButton, MouseExitEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Window, canvas,
    deferred, div, prelude::*,
};
use gpui_base::motion::Presence;
use std::time::Duration;

/// After a drag ends out of our windows, how long an Escape that ended it can take to arrive.
const ESCAPE_DELAY: Duration = Duration::from_millis(60);

/// Over everything in a window while something is held. The panes and the tabs under it do not
/// see the pointer, but they can still ask where it is.
pub fn layer(
    workspace: &Entity<Workspace>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let state = drag(cx);
    state.read(cx).held.as_ref()?;
    let host = workspace.read(cx).host(cx).clone();
    let chip = chip_view(&state, &host, window, cx);
    let is_carried = state.read(cx).carried().is_some();
    let workspace = workspace.clone();
    let cover = canvas(
        move |bounds, window, _| {
            // A press that has not moved is still for what is under it.
            is_carried.then(|| window.insert_hitbox(bounds, HitboxBehavior::BlockMouse))
        },
        move |_, _: Option<Hitbox>, window: &mut Window, _: &mut App| {
            if is_carried {
                window.set_window_cursor_style(CursorStyle::ClosedHand);
            }
            listen(workspace.clone(), window);
        },
    );
    let layer = div()
        .absolute()
        .inset_0()
        .child(cover.absolute().size_full())
        .children(chip);
    Some(deferred(layer).with_priority(1).into_any_element())
}

fn listen(workspace: Entity<Workspace>, window: &mut Window) {
    // Before the bar, the sidebar and the panes, that then say what is under the pointer.
    window.on_mouse_event(|event: &MouseMoveEvent, phase, window, cx| {
        if phase.capture() {
            follow(event, window, cx);
        }
    });
    window.on_mouse_event(|_: &MouseExitEvent, phase, _, cx| {
        if phase.capture() {
            drag(cx).update(cx, |drag, cx| drag.leave(cx));
        }
    });
    let here = workspace.clone();
    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
        if phase.capture() && event.button == MouseButton::Left {
            release(&here, event.position, window, cx);
        }
    });
    window.on_mouse_event(move |event: &FileDropEvent, phase, _, cx| {
        if phase.capture() && matches!(event, FileDropEvent::Ended) {
            end_outside(workspace.clone(), cx);
        }
    });
}

fn follow(event: &MouseMoveEvent, window: &mut Window, cx: &mut App) {
    let state = drag(cx);
    let id = window.window_handle().window_id();
    if event.pressed_button.is_none() {
        // The release went to nobody.
        let lost = |drag: &mut Drag| drag.held.as_ref().is_some_and(|held| !held.out);
        state.update(cx, |drag, cx| {
            if lost(drag) {
                drag.cancel(cx);
            }
        });
        return;
    }
    state.update(cx, |drag, cx| {
        drag.move_to(id, event.position, event.modifiers, cx)
    });
    let Some(held) = &state.read(cx).held else {
        return;
    };
    let inside = content_bounds(window).contains(&event.position);
    if held.out || inside || held.from != id || !matches!(held.phase, Phase::Carried) {
        return;
    }
    // The first move can be out already, before anything is drawn.
    let Some(drawn) = held.drawn else { return };
    let radius = Metrics::get(cx).tab_height / 2.;
    let picture = window.drag_picture(drawn, radius, chip::FROM_POINTER);
    let picture =
        picture.inspect_err(|error| eprintln!("dinorex: a drag without picture: {error}"));
    let out = window.start_window_drag(picture.ok());
    state.update(cx, |drag, cx| {
        if let Some(held) = &mut drag.held {
            held.out = out;
            cx.notify();
        }
    });
}

fn release(workspace: &Entity<Workspace>, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let state = drag(cx);
    if state.read(cx).carried().is_none() {
        let click = state.update(cx, |drag, cx| drag.take_click(cx));
        if let Some((session, tab)) = click {
            workspace.update(cx, |workspace, cx| workspace.go_to(&session, &tab, cx));
        }
        return;
    }
    let is_outside = !content_bounds(window).contains(&at);
    let has_target = state
        .read(cx)
        .held
        .as_ref()
        .is_some_and(|held| held.target.is_some());
    if !has_target && !is_outside {
        state.update(cx, |drag, cx| drag.cancel(cx));
        return;
    }
    let Some((load, target)) = state.update(cx, |drag, cx| drag.release(cx)) else {
        return;
    };
    match target {
        Some(target) => workspace.update(cx, |workspace, cx| {
            workspace.land(load, target, window, cx);
        }),
        None => workspace.update(cx, |workspace, cx| workspace.land_outside(load, cx)),
    }
}

/// The compositor says the same for an Escape and for a release where nothing takes the drag. The
/// key arrives just after, and then the window cancels.
fn end_outside(workspace: Entity<Workspace>, cx: &mut App) {
    let state = drag(cx);
    let (count, out) = {
        let drag = state.read(cx);
        (drag.count, drag.held.as_ref().is_some_and(|held| held.out))
    };
    if !out {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(ESCAPE_DELAY).await;
        cx.update(|cx| {
            if state.read(cx).count != count {
                return;
            }
            let released = state.update(cx, |drag, cx| drag.release(cx));
            if let Some((load, _)) = released {
                workspace.update(cx, |workspace, cx| workspace.land_outside(load, cx));
            }
        });
    })
    .detach();
}

/// `host`: the one that the window shows.
fn chip_view(
    state: &Entity<Drag>,
    host: &HostId,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let id = window.window_handle().window_id();
    let held = state.read(cx).held.as_ref()?;
    let (mut chip, count) = (held.load.chip.clone(), state.read(cx).count);
    if held.load.host != *host {
        chip.title = format!("Stays on {}", hosts::name_of(&held.load.host, cx)).into();
    }
    let room = content_bounds(window);
    let size = chip::size_of(&chip, window, cx);
    let (bounds, opacity) = match held.phase {
        Phase::Pressed => return None,
        Phase::Carried if held.in_place => return None,
        Phase::Carried => {
            let (over, at) = held.pointer?;
            if held.out || over != id {
                return None;
            }
            let place = chip::place(size, at, room);
            state.update(cx, |drag, _| {
                if let Some(held) = &mut drag.held {
                    held.drawn = Some(place);
                }
            });
            (place, 1.)
        }
        Phase::Returning(_) if held.in_place => {
            state.update(cx, |drag, _| drag.held = None);
            return None;
        }
        Phase::Returning(from) => {
            let (home, is_here) = (held.load.pressed_at, held.from == id);
            if !is_here {
                return None;
            }
            let policy = Motion::PaneMove.transition(Settings::get(cx).animation);
            let way = Presence::new(format!("chip-back-{count}"), true).transition(policy);
            let done = way.sample(window, cx).progress;
            if done >= 1. {
                state.update(cx, |drag, _| drag.held = None);
                return None;
            }
            let at = from + (home - from) * done;
            (chip::place(size, at, room), (1. - done).min(1.))
        }
    };
    let bounds = Bounds::new(bounds.origin - room.origin, bounds.size);
    let view = div()
        .absolute()
        .left(bounds.left())
        .top(bounds.top())
        .w(bounds.size.width)
        .h(bounds.size.height)
        .opacity(opacity)
        .child(chip::view(&chip, window, cx));
    Some(view.into_any_element())
}
