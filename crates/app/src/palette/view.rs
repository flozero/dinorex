//! Where the palette is drawn: over the window, or beside what opened it.

use super::{Place, Recorder};
use crate::window_frame::content_size;
use crate::workspace::Workspace;
use dinorex_ui::picker::Kind;
use dinorex_ui::{Metrics, Motion, Settings, ToolbarPlacement, scaled};
use gpui::{
    AnyElement, App, Bounds, Entity, IntoElement, Pixels, Size, Window, deferred, div, prelude::*,
    px,
};
use gpui_base::motion::Presence;

/// Between a list and what it opens beside.
const GAP: Pixels = px(4.);
/// Less room than this under a terminal cursor sends the list above it.
const LEAST_BELOW: Pixels = px(260.);
/// From an edge of the window to the list.
const EDGE: Pixels = px(2.);

/// A click outside must reach what is under it: the layer has nothing that stops it.
pub fn layer(
    workspace: &Entity<Workspace>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let palette = workspace.read(cx).palette.as_ref()?;
    let (picker, kind, place) = (palette.picker.clone(), palette.kind, palette.place);
    let is_open = !palette.closing;
    let room = content_size(window);
    let over = div().absolute().inset_0();

    if let Some(recorder) = &palette.recorder {
        let view = recorder.view(workspace, room, window, cx);
        return Some(deferred(over.child(view)).into_any_element());
    }
    picker.update(cx, |picker, _| picker.set_room(room));
    if kind != Kind::Popup {
        return Some(deferred(over.child(picker)).into_any_element());
    }

    let motion = match is_open {
        true => Motion::PopupIn,
        false => Motion::PopupOut,
    };
    let presence = Presence::new(format!("palette-{}", picker.entity_id()), is_open)
        .transition(motion.transition(Settings::get(cx).animation))
        .sample(window, cx);
    if !presence.should_render() {
        workspace.update(cx, |workspace, _| workspace.drop_palette());
        return None;
    }
    let shown = presence.progress;
    let list = |corner| scaled(picker, 0.97 + 0.03 * shown, shown).around(0., corner);
    let spot = div().absolute();
    let spot = match place {
        Place::UnderSessions => {
            let metrics = Metrics::get(cx);
            let edge = (metrics.bar_height + metrics.tab_track_height) / 2. + GAP;
            let spot = spot.left(EDGE);
            match Settings::get(cx).toolbar_placement {
                ToolbarPlacement::Below => spot.bottom(edge).child(list(1.)),
                _ => spot.top(edge).child(list(0.)),
            }
        }
        Place::Cursor(cursor) => {
            let place = beside(cursor, room, window);
            let spot = spot.left(place.left);
            match place.edge {
                Edge::Below(top) => spot.top(top).child(list(0.)),
                Edge::Above(bottom) => spot.bottom(bottom).child(list(1.)),
            }
        }
    };
    Some(deferred(over.child(spot)).into_any_element())
}

struct Beside {
    left: Pixels,
    edge: Edge,
}

enum Edge {
    /// The top of the list, from the top of the window.
    Below(Pixels),
    /// The bottom of the list, from the bottom of the window.
    Above(Pixels),
}

fn beside(cursor: Bounds<Pixels>, room: Size<Pixels>, window: &Window) -> Beside {
    let (_, widest) = Kind::Popup.sizes().width;
    // The cursor is placed in the window, that can have a shadow around what it shows.
    let start = crate::window_frame::content_bounds(window).origin;
    let (left, top) = (cursor.left() - start.x, cursor.top() - start.y);
    let below = top + cursor.size.height + GAP;
    Beside {
        left: left.min(room.width - widest - EDGE).max(EDGE),
        edge: match room.height - below < LEAST_BELOW && top > room.height / 2. {
            true => Edge::Above(room.height - top + GAP),
            false => Edge::Below(below),
        },
    }
}

impl Recorder {
    /// The card, in place of the page of the shortcuts.
    fn view(
        &self,
        workspace: &Entity<Workspace>,
        room: Size<Pixels>,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let (width, _) = Kind::Palette.sizes().width;
        let width = width.min(room.width - px(20.));
        let workspace = workspace.clone();
        self.card(width, window, cx)
            .left((room.width - width) / 2.)
            .on_mouse_down_out(move |_, window, cx| {
                workspace.update(cx, |workspace, cx| workspace.close_palette(window, cx))
            })
            .into_any_element()
    }
}
