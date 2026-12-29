//! The edge of a window without buttons: round corners, shadow and resize zones.
//!
//! Next to another window or the screen's edge, the compositor owns the edge:
//! the corners are square, and there is no shadow and no resize zone.

use crate::edges::{self, EDGES};
use dinorex_ui::{Elevation, Theme, hairline};
use gpui::{
    App, Bounds, BoxShadow, Corners, Decorations, Div, IntoElement, MouseButton, ParentElement,
    Pixels, ResizeEdge, Size, Styled, Tiling, Window, div, point, prelude::*, px, size,
};

/// Room for the shadow around a floating window.
pub const FLOATING_INSET: Pixels = px(24.);

/// How far a resize zone reaches inside and outside the visible edge.
const GRIP: Pixels = px(5.);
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
    let radius = match floating {
        true => Elevation::Window.radius(),
        false => px(0.),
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

    if !floating {
        return div().size_full().child(filled(content, cx));
    }
    floating_frame(content, window, cx).children(EDGES.map(resize_zone))
}

fn filled(content: impl IntoElement, cx: &App) -> Div {
    let theme = Theme::get(cx);
    div()
        .size_full()
        .overflow_hidden()
        .bg(theme.surfaces.window)
        .text_color(theme.surfaces.text)
        .child(content)
}

/// Round corners and a shadow around the content, in a window with room for them.
pub fn floating_frame(content: impl IntoElement, window: &Window, cx: &App) -> Div {
    let theme = Theme::get(cx);
    let frame = filled(content, cx).rounded(Elevation::Window.radius());
    let mut shadows = Elevation::Window.shadows(theme.dark, hairline(window));
    let rim = BoxShadow::new(px(0.), px(0.), theme.surfaces.window_rim).spread_radius(px(1.));
    let top = BoxShadow::new(px(0.), hairline(window), theme.surfaces.window_rim_top);
    shadows.extend([rim.inset(), top.inset()]);
    div()
        .relative()
        .size_full()
        .p(FLOATING_INSET)
        .child(frame.shadow(shadows))
}

fn resize_zone(edge: ResizeEdge) -> Div {
    edges::zone(edge, FLOATING_INSET, GRIP).on_mouse_down(
        MouseButton::Left,
        move |_, window, cx| {
            cx.stop_propagation();
            window.start_window_resize(edge);
        },
    )
}
