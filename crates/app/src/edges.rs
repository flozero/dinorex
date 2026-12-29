//! The zones around something that resize it.

use gpui::{CursorStyle, Div, Pixels, ResizeEdge, div, prelude::*, px};

/// The corners come last, so that they are above the sides.
pub const EDGES: [ResizeEdge; 8] = [
    ResizeEdge::Top,
    ResizeEdge::Bottom,
    ResizeEdge::Left,
    ResizeEdge::Right,
    ResizeEdge::TopLeft,
    ResizeEdge::TopRight,
    ResizeEdge::BottomLeft,
    ResizeEdge::BottomRight,
];

/// The side of the zones at the corners.
const CORNER: Pixels = px(16.);

pub fn cursor(edge: ResizeEdge) -> CursorStyle {
    match edge {
        ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
        ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
    }
}

/// Goes in a container whose edges are `inset` away. It reaches `grip` on both sides of the edge.
pub fn zone(edge: ResizeEdge, inset: Pixels, grip: Pixels) -> Div {
    let start = inset - grip;
    let zone = div().absolute();
    let zone = match edge {
        ResizeEdge::Top => zone.top(start).left(start).right(start).h(grip * 2.),
        ResizeEdge::Bottom => zone.bottom(start).left(start).right(start).h(grip * 2.),
        ResizeEdge::Left => zone.left(start).top(start).bottom(start).w(grip * 2.),
        ResizeEdge::Right => zone.right(start).top(start).bottom(start).w(grip * 2.),
        ResizeEdge::TopLeft => zone.top(start).left(start).size(CORNER),
        ResizeEdge::TopRight => zone.top(start).right(start).size(CORNER),
        ResizeEdge::BottomLeft => zone.bottom(start).left(start).size(CORNER),
        ResizeEdge::BottomRight => zone.bottom(start).right(start).size(CORNER),
    };
    zone.cursor(cursor(edge))
}
