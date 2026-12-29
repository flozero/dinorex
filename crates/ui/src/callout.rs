//! A card with an arrow that points at what it is about.

use crate::{Elevation, Theme, hairline};
use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Path, PathBuilder, Pixels, Point, Position, Size, Style, Styled, Window, canvas,
    point, px, size,
};
use std::cell::Cell;
use std::rc::Rc;

const RADIUS: Pixels = px(20.);
/// The least radius of a corner that makes room for the arrow.
const TIGHT_RADIUS: Pixels = px(8.);
const ARROW_HEIGHT: Pixels = px(8.);
/// Half of the width of the arrow, where it leaves the card.
const ARROW_HALF: Pixels = px(14.);
/// Between the arrow and what it points at.
const GAP: Pixels = px(1.);
/// Between the card and the edges of the window.
const MARGIN: Pixels = px(6.);

/// Where the thing a callout points at was drawn. Clone it into the view that draws the thing.
#[derive(Clone, Default)]
pub struct Target(Rc<Cell<Option<Bounds<Pixels>>>>);

impl Target {
    /// Put it in the thing to point at. It takes no room.
    pub fn mark(&self) -> impl IntoElement + use<> {
        let place = self.0.clone();
        canvas(move |bounds, _, _| place.set(Some(bounds)), |_, _, _, _| ())
            .absolute()
            .size_full()
    }

    pub fn bounds(&self) -> Option<Bounds<Pixels>> {
        self.0.get()
    }
}

/// Draws `child` on a card that points at the target, inside the parent. While it opens or closes,
/// `progress` goes from 0 to 1 or back. A card without target is at the top of the parent.
pub fn callout(child: impl IntoElement, target: &Target, progress: f32) -> Callout {
    Callout {
        child: child.into_any_element(),
        target: target.clone(),
        progress,
    }
}

pub struct Callout {
    child: AnyElement,
    target: Target,
    progress: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    card: Bounds<Pixels>,
    /// Where the arrow ends, and whether it goes up.
    tip: Option<(Point<Pixels>, bool)>,
}

/// Under the target if there is room, else above it.
fn place(card: Size<Pixels>, target: Option<Bounds<Pixels>>, room: Bounds<Pixels>) -> Place {
    let left_for = |center: Pixels| {
        let most = room.right() - MARGIN - card.width;
        (center - card.width / 2.)
            .min(most)
            .max(room.left() + MARGIN)
    };
    let Some(target) = target.filter(|target| room.intersects(target)) else {
        let origin = point(left_for(room.center().x), room.top() + px(76.));
        return Place {
            card: Bounds::new(origin, card),
            tip: None,
        };
    };
    let left = left_for(target.center().x);
    let below = target.bottom() + GAP + ARROW_HEIGHT;
    let is_below = below + card.height + MARGIN <= room.bottom();
    let top = match is_below {
        true => below,
        false => target.top() - GAP - ARROW_HEIGHT - card.height,
    };
    let card = Bounds::new(point(left, top), card);
    let reach = TIGHT_RADIUS + ARROW_HALF;
    let x = target.center().x;
    let x = x.min(card.right() - reach).max(card.left() + reach);
    let tip = match is_below {
        true => point(x, card.top() - ARROW_HEIGHT),
        false => point(x, card.bottom() + ARROW_HEIGHT),
    };
    Place {
        card,
        tip: Some((tip, is_below)),
    }
}

/// The radius of the corners of the card: top left, top right, bottom right, bottom left. The
/// corner next to the arrow is smaller when the arrow is near it.
fn corners(place: &Place) -> [Pixels; 4] {
    let mut corners = [RADIUS; 4];
    if let Some((tip, up)) = place.tip {
        let room = |edge: Pixels| (edge.abs() - ARROW_HALF).min(RADIUS).max(TIGHT_RADIUS);
        let (left, right) = if up { (0, 1) } else { (3, 2) };
        corners[left] = room(tip.x - place.card.left());
        corners[right] = room(place.card.right() - tip.x);
    }
    corners
}

/// The edge of the card and of its arrow, as one line.
fn outline(place: &Place, mut path: PathBuilder) -> Option<Path> {
    // Of a quarter of a circle drawn with a Bézier curve.
    const ROUND: f32 = 0.5523;
    let Bounds { origin, size } = place.card;
    let (left, top) = (origin.x, origin.y);
    let (right, bottom) = (left + size.width, top + size.height);
    let [top_left, top_right, bottom_right, bottom_left] = corners(place);
    let pull = |radius: Pixels| radius * (1. - ROUND);

    // From the edge to the tip, then to the edge on the other side.
    let arrow = |path: &mut PathBuilder, tip: Point<Pixels>, edge: Pixels, side: f32| {
        let up = (tip.y - edge) * 0.86;
        let half = ARROW_HALF * side;
        let near = px(2.4) * side;
        path.line_to(point(tip.x - half, edge));
        path.cubic_bezier_to(
            point(tip.x - near, edge + up),
            point(tip.x - half * 0.55, edge),
            point(tip.x - half * 0.38, edge + up * 0.72),
        );
        path.curve_to(point(tip.x + near, edge + up), tip);
        path.cubic_bezier_to(
            point(tip.x + half, edge),
            point(tip.x + half * 0.38, edge + up * 0.72),
            point(tip.x + half * 0.55, edge),
        );
    };

    path.move_to(point(left + top_left, top));
    if let Some((tip, true)) = place.tip {
        arrow(&mut path, tip, top, 1.);
    }
    path.line_to(point(right - top_right, top));
    path.cubic_bezier_to(
        point(right, top + top_right),
        point(right - pull(top_right), top),
        point(right, top + pull(top_right)),
    );
    path.line_to(point(right, bottom - bottom_right));
    path.cubic_bezier_to(
        point(right - bottom_right, bottom),
        point(right, bottom - pull(bottom_right)),
        point(right - pull(bottom_right), bottom),
    );
    if let Some((tip, false)) = place.tip {
        arrow(&mut path, tip, bottom, -1.);
    }
    path.line_to(point(left + bottom_left, bottom));
    path.cubic_bezier_to(
        point(left, bottom - bottom_left),
        point(left + pull(bottom_left), bottom),
        point(left, bottom - pull(bottom_left)),
    );
    path.line_to(point(left, top + top_left));
    path.cubic_bezier_to(
        point(left + top_left, top),
        point(left, top + pull(top_left)),
        point(left + pull(top_left), top),
    );
    path.close();
    path.build().ok()
}

impl Callout {
    /// It grows out of the tip of its arrow.
    fn animated<R>(
        &mut self,
        place: &Place,
        window: &mut Window,
        f: impl FnOnce(&mut AnyElement, &mut Window) -> R,
    ) -> R {
        let from = place.tip.map_or(place.card.center(), |(tip, _)| tip);
        let scale = 0.94 + 0.06 * self.progress;
        let child = &mut self.child;
        window.with_element_opacity(Some(self.progress), |window| {
            window.with_scale(from, scale, |window| f(child, window))
        })
    }
}

impl Element for Callout {
    type RequestLayoutState = LayoutId;
    type PrepaintState = Place;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, LayoutId) {
        let child = self.child.request_layout(window, cx);
        let style = Style {
            position: Position::Absolute,
            size: size(gpui::relative(1.).into(), gpui::relative(1.).into()),
            // The card has the size of its content, not of the window.
            align_items: Some(gpui::AlignItems::FlexStart),
            display: gpui::Display::Flex,
            ..Default::default()
        };
        (window.request_layout(style, [child], cx), child)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        child: &mut LayoutId,
        window: &mut Window,
        cx: &mut App,
    ) -> Place {
        let laid_out = window.layout_bounds(*child);
        let place = place(laid_out.size, self.target.0.get(), bounds);
        let offset = place.card.origin - laid_out.origin;
        self.animated(&place, window, |child, window| {
            window.with_element_offset(offset, |window| child.prepaint(window, cx))
        });
        place
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut LayoutId,
        place: &mut Place,
        window: &mut Window,
        cx: &mut App,
    ) {
        let theme = Theme::get(cx);
        let line = hairline(window);
        let mut shadows = Elevation::Popup.shadows(theme.dark, line);
        // The first one is a line around the card: the arrow would cut it.
        shadows.remove(0);
        let (fill, edge) = (theme.surfaces.card, theme.surfaces.card_edge);
        let place = *place;
        self.animated(&place, window, |child, window| {
            window.paint_drop_shadows(place.card, RADIUS.into(), &shadows);
            if let Some(path) = outline(&place, PathBuilder::fill()) {
                window.paint_path(path, fill);
            }
            if let Some(path) = outline(&place, PathBuilder::stroke(line)) {
                window.paint_path(path, edge);
            }
            child.paint(window, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CARD: Size<Pixels> = Size {
        width: px(220.),
        height: px(95.),
    };

    fn window() -> Bounds<Pixels> {
        Bounds::new(point(px(0.), px(0.)), size(px(1000.), px(600.)))
    }

    fn target(x: f32, y: f32) -> Option<Bounds<Pixels>> {
        Some(Bounds::new(point(px(x), px(y)), size(px(20.), px(20.))))
    }

    #[test]
    fn the_card_is_under_its_target_and_points_at_it() {
        let place = place(CARD, target(500., 20.), window());
        assert_eq!(place.card.origin, point(px(400.), px(49.)));
        assert_eq!(place.tip, Some((point(px(510.), px(41.)), true)));
    }

    #[test]
    fn the_card_stays_in_the_window_and_the_arrow_on_the_card() {
        let right = place(CARD, target(975., 20.), window());
        assert_eq!(right.card.right(), px(994.));
        assert_eq!(right.tip.unwrap().0.x, px(972.));
        assert_eq!(corners(&right), [RADIUS, TIGHT_RADIUS, RADIUS, RADIUS]);
        let low = place(CARD, target(500., 570.), window());
        assert_eq!(low.card.bottom(), px(561.));
        assert_eq!(low.tip, Some((point(px(510.), px(569.)), false)));
    }

    #[test]
    fn without_target_there_is_no_arrow() {
        assert_eq!(place(CARD, None, window()).tip, None);
        // Scrolled out of the window.
        assert_eq!(place(CARD, target(2000., 0.), window()).tip, None);
    }
}
