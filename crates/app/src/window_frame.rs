//! The edge of a window without buttons: round corners, shadow and resize zones.
//!
//! Next to another window or the screen's edge, the compositor owns the edge:
//! the corners are square, and there is no shadow and no resize zone.

use dinorex_ui::{Elevation, Theme, hairline};
use gpui::{
    App, Bounds, BoxShadow, Corners, CursorStyle, Decorations, Div, IntoElement, MouseButton,
    ParentElement, Pixels, ResizeEdge, Size, Styled, Tiling, Window, div, point, prelude::*, px,
    size,
};

/// Room for the shadow around a floating window.
pub const FLOATING_INSET: Pixels = px(24.);

/// How far a resize zone reaches inside and outside the visible edge.
const GRIP: Pixels = px(5.);
/// The side of the zones at the corners.
const CORNER: Pixels = px(16.);

const EDGES: [ResizeEdge; 8] = [
    ResizeEdge::Top,
    ResizeEdge::Bottom,
    ResizeEdge::Left,
    ResizeEdge::Right,
    // Last, so that they are above the sides.
    ResizeEdge::TopLeft,
    ResizeEdge::TopRight,
    ResizeEdge::BottomLeft,
    ResizeEdge::BottomRight,
];

/// The size of the window without the room for its shadow.
pub fn content_size(window: &Window) -> Size<Pixels> {
    let inset = if is_floating(window) {
        FLOATING_INSET
    } else {
        px(0.)
    };
    let viewport = window.viewport_size();
    size(viewport.width - inset * 2., viewport.height - inset * 2.)
}

/// The same, with its place in the window.
pub fn content_bounds(window: &Window) -> Bounds<Pixels> {
    let size = content_size(window);
    let around = window.viewport_size() - size;
    Bounds::new(point(around.width / 2., around.height / 2.), size)
}

fn tiling(window: &Window) -> Tiling {
    match window.window_decorations() {
        Decorations::Client { tiling } => tiling,
        Decorations::Server => Tiling::tiled(),
    }
}

fn is_floating(window: &Window) -> bool {
    !tiling(window).is_tiled() && !window.is_maximized() && !window.is_fullscreen()
}

pub fn window_frame(content: impl IntoElement, window: &mut Window, cx: &App) -> Div {
    let floating = is_floating(window);
    let (inset, radius) = if floating {
        (FLOATING_INSET, Elevation::Window.radius())
    } else {
        (px(0.), px(0.))
    };
    // GPUI leaves out the tiled sides itself. Told before the window floats again, it asks for
    // enough room for the shadow. A window tiled on some sides only has no shadow at all.
    let is_partly_tiled = !floating && tiling(window) != Tiling::tiled();
    window.set_client_inset(if is_partly_tiled {
        px(0.)
    } else {
        FLOATING_INSET
    });
    window.set_client_corner_radii(Corners::all(radius));

    let theme = Theme::get(cx);
    let frame = div()
        .size_full()
        .rounded(radius)
        .overflow_hidden()
        .bg(theme.surfaces.window)
        .text_color(theme.surfaces.text)
        .child(content);
    if !floating {
        return div().size_full().child(frame);
    }

    let mut shadows = Elevation::Window.shadows(theme.dark, hairline(window));
    let rim = BoxShadow::new(px(0.), px(0.), theme.surfaces.window_rim).spread_radius(px(1.));
    let top = BoxShadow::new(px(0.), hairline(window), theme.surfaces.window_rim_top);
    shadows.extend([rim.inset(), top.inset()]);
    div()
        .relative()
        .size_full()
        .p(inset)
        .child(frame.shadow(shadows))
        .children(EDGES.map(resize_zone))
}

fn cursor(edge: ResizeEdge) -> CursorStyle {
    match edge {
        ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
        ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
    }
}

fn resize_zone(edge: ResizeEdge) -> Div {
    let start = FLOATING_INSET - GRIP;
    let zone = div().absolute();
    let zone = match edge {
        ResizeEdge::Top => zone.top(start).left(start).right(start).h(GRIP * 2.),
        ResizeEdge::Bottom => zone.bottom(start).left(start).right(start).h(GRIP * 2.),
        ResizeEdge::Left => zone.left(start).top(start).bottom(start).w(GRIP * 2.),
        ResizeEdge::Right => zone.right(start).top(start).bottom(start).w(GRIP * 2.),
        ResizeEdge::TopLeft => zone.top(start).left(start).size(CORNER),
        ResizeEdge::TopRight => zone.top(start).right(start).size(CORNER),
        ResizeEdge::BottomLeft => zone.bottom(start).left(start).size(CORNER),
        ResizeEdge::BottomRight => zone.bottom(start).right(start).size(CORNER),
    };
    zone.cursor(cursor(edge))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            window.start_window_resize(edge);
        })
}
