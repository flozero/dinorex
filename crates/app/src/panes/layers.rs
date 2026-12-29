//! The layout and the floating layers of a tab, and where the floating ones go. Only numbers here.

use dinorex_ui::{Metrics, MinimizedCorner};
use gpui::{Bounds, Pixels, Point, ResizeEdge, Size, point, px, size};
use rex_client::{BlockId, LayerId, Node, Rect, Window as Tab};

/// What a new floating pane takes of the tab.
const NEW_SHARE: f64 = 0.6;
/// A floated pane is not larger than this share of the tab.
const LARGEST_SHARE: f64 = 0.7;
/// From one new floating pane to the next, and to the edges of the tab.
const STEP: f64 = 0.04;

/// Everything a tab holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layers {
    /// `None` when only floating panes are left.
    pub tiled: Option<Node>,
    /// From back to front.
    pub floats: Vec<Float>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Float {
    pub id: LayerId,
    pub layout: Node,
    /// In shares of the tab.
    pub bounds: Rect,
    pub is_minimized: bool,
}

impl Layers {
    pub fn of(tab: &Tab) -> Self {
        let floats = tab.floating().filter_map(|layer| {
            Some(Float {
                id: layer.id.clone(),
                layout: layer.layout.clone()?,
                bounds: layer.bounds,
                is_minimized: layer.is_minimized(),
            })
        });
        Self {
            tiled: tab.tiled().and_then(|layer| layer.layout.clone()),
            floats: floats.collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.tiled.is_none() && self.floats.is_empty()
    }

    /// The layout first, then the floating layers.
    pub fn blocks(&self) -> Vec<&BlockId> {
        let floats = self.floats.iter().map(|float| &float.layout);
        self.tiled
            .iter()
            .chain(floats)
            .flat_map(Node::blocks)
            .collect()
    }

    /// The layout with this block.
    pub fn layout_of(&self, block: &BlockId) -> Option<&Node> {
        let floats = self.floats.iter().map(|float| &float.layout);
        let mut all = self.tiled.iter().chain(floats);
        all.find(|layout| layout.blocks().contains(&block))
    }
}

/// Where a layer is on screen. In a small window it keeps a useful size, and stays inside.
pub fn place(share: Rect, area: Size<Pixels>, smallest: Size<Pixels>) -> Bounds<Pixels> {
    let at = |share: f64, whole: Pixels| (whole * share as f32).round();
    let width = at(share.w, area.width).max(smallest.width).min(area.width);
    let height = at(share.h, area.height)
        .max(smallest.height)
        .min(area.height);
    let origin = point(at(share.x, area.width), at(share.y, area.height));
    inside(Bounds::new(origin, size(width, height)), area)
}

/// The same place in shares of the tab.
pub fn share(bounds: Bounds<Pixels>, area: Size<Pixels>) -> Rect {
    let of = |length: Pixels, whole: Pixels| f64::from(length / whole.max(px(1.)));
    Rect {
        x: of(bounds.left(), area.width),
        y: of(bounds.top(), area.height),
        w: of(bounds.size.width, area.width),
        h: of(bounds.size.height, area.height),
    }
    .fitted()
}

/// Moved as little as it takes to be all in the area.
fn inside(bounds: Bounds<Pixels>, area: Size<Pixels>) -> Bounds<Pixels> {
    let last = point(
        area.width - bounds.size.width,
        area.height - bounds.size.height,
    );
    let origin = bounds.origin.min(&last).max(&Point::default());
    Bounds::new(origin, bounds.size)
}

pub fn moved(from: Bounds<Pixels>, by: Point<Pixels>, area: Size<Pixels>) -> Bounds<Pixels> {
    inside(Bounds::new(from.origin + by, from.size), area)
}

/// Pulls an edge or a corner. The other sides stay.
pub fn resized(
    from: Bounds<Pixels>,
    edge: ResizeEdge,
    by: Point<Pixels>,
    area: Size<Pixels>,
    smallest: Size<Pixels>,
) -> Bounds<Pixels> {
    use ResizeEdge::*;
    let (mut left, mut right) = (from.left(), from.right());
    let (mut top, mut bottom) = (from.top(), from.bottom());
    let smallest = smallest.min(&from.size);
    if matches!(edge, Left | TopLeft | BottomLeft) {
        left = (left + by.x).min(right - smallest.width).max(px(0.));
    }
    if matches!(edge, Right | TopRight | BottomRight) {
        right = (right + by.x).max(left + smallest.width).min(area.width);
    }
    if matches!(edge, Top | TopLeft | TopRight) {
        top = (top + by.y).min(bottom - smallest.height).max(px(0.));
    }
    if matches!(edge, Bottom | BottomLeft | BottomRight) {
        bottom = (bottom + by.y).max(top + smallest.height).min(area.height);
    }
    Bounds::from_corners(point(left, top), point(right, bottom))
}

/// Whether a drag from this edge goes along it: that moves the layer instead.
pub fn goes_along(edge: ResizeEdge, moved: Point<Pixels>) -> bool {
    match edge {
        ResizeEdge::Top | ResizeEdge::Bottom => moved.x.abs() > moved.y.abs(),
        ResizeEdge::Left | ResizeEdge::Right => moved.y.abs() > moved.x.abs(),
        _ => false,
    }
}

/// For a new floating pane: in the middle, a step further for each one that is there already.
pub fn new_place(floats: &[Rect]) -> Rect {
    let start = (1. - NEW_SHARE) / 2.;
    let mut at = start;
    let is_taken = |at: f64| {
        let near = |one: f64| (one - at).abs() < STEP / 2.;
        floats.iter().any(|float| near(float.x) && near(float.y))
    };
    while is_taken(at) && at + NEW_SHARE + STEP <= 1. {
        at += STEP;
    }
    Rect {
        x: at,
        y: at,
        w: NEW_SHARE,
        h: NEW_SHARE,
    }
}

/// The size that a pane of the layout takes when it floats, in shares of the tab.
fn floated(w: f64, h: f64) -> (f64, f64) {
    let smaller = |share: f64| (share - 2. * STEP).clamp(STEP, LARGEST_SHARE);
    (smaller(w), smaller(h))
}

pub fn floated_size(pane: Bounds<Pixels>, area: Size<Pixels>) -> Size<Pixels> {
    let pane = share(pane, area);
    let (w, h) = floated(pane.w, pane.h);
    size(area.width * w as f32, area.height * h as f32)
}

/// For a pane that leaves the layout: over its place, a little smaller.
pub fn floated_place(pane: Rect) -> Rect {
    let (w, h) = floated(pane.w, pane.h);
    Rect {
        x: pane.x + (pane.w - w) / 2.,
        y: pane.y + (pane.h - h) / 2.,
        w,
        h,
    }
}

/// The places of the minimized layers, in a row from that corner. A full row goes on in another.
pub fn capsules(
    count: usize,
    corner: MinimizedCorner,
    area: Size<Pixels>,
    metrics: &Metrics,
) -> Vec<Bounds<Pixels>> {
    let (gap, margin) = (metrics.capsule_gap, metrics.capsule_margin);
    let room = area.width - margin * 2.;
    let one = size(
        metrics.capsule.width.min(room).max(px(0.)),
        metrics.capsule.height,
    );
    let in_row = (((room + gap) / (one.width + gap)) as usize).max(1);
    // They do not cover the headers.
    let top = margin + metrics.pane_header;
    let place = |index: usize| {
        let (row, column) = (index / in_row, index % in_row);
        let across = margin + (one.width + gap) * column as f32;
        let down = (one.height + gap) * row as f32;
        let x = match corner.is_left() {
            true => across,
            false => area.width - across - one.width,
        };
        let y = match corner.is_top() {
            true => top + down,
            false => area.height - margin - down - one.height,
        };
        Bounds::new(point(x, y), one)
    };
    (0..count).map(place).collect()
}

/// The corner of the area nearest to a point.
pub fn nearest_corner(at: Point<Pixels>, area: Size<Pixels>) -> MinimizedCorner {
    let (left, top) = (at.x < area.width / 2., at.y < area.height / 2.);
    match (left, top) {
        (true, true) => MinimizedCorner::TopLeft,
        (false, true) => MinimizedCorner::TopRight,
        (true, false) => MinimizedCorner::BottomLeft,
        (false, false) => MinimizedCorner::BottomRight,
    }
}

#[cfg(test)]
mod tests {
    use super::super::places::tests::at;
    use super::*;
    use dinorex_ui::Density;

    const AREA: Size<Pixels> = size(px(1000.), px(600.));
    const SMALLEST: Size<Pixels> = size(px(160.), px(120.));

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn a_layer_stays_whole_and_usable_in_a_small_window() {
        let corner = rect(0.75, 0.75, 0.25, 0.25);
        assert_eq!(place(corner, AREA, SMALLEST), at(750., 450., 250., 150.));
        let small = size(px(300.), px(100.));
        assert_eq!(place(corner, small, SMALLEST), at(140., 0., 160., 100.));
    }

    #[test]
    fn a_place_and_its_share_say_the_same() {
        let bounds = at(120., 60., 400., 333.);
        assert_eq!(place(share(bounds, AREA), AREA, SMALLEST), bounds);
        let edge = at(600., 300., 400., 300.);
        let edge = share(edge, AREA);
        assert!(edge.x + edge.w <= 1. && edge.y + edge.h <= 1.);
    }

    #[test]
    fn a_moved_layer_stops_at_the_edges() {
        let from = at(100., 100., 400., 300.);
        let by = |x: f32, y: f32| moved(from, point(px(x), px(y)), AREA);
        assert_eq!(by(50., -20.), at(150., 80., 400., 300.));
        assert_eq!(by(900., 900.), at(600., 300., 400., 300.));
        assert_eq!(by(-900., -900.), at(0., 0., 400., 300.));
    }

    #[test]
    fn only_the_pulled_sides_move() {
        let from = at(100., 100., 400., 300.);
        let pull = |edge, x: f32, y: f32| resized(from, edge, point(px(x), px(y)), AREA, SMALLEST);
        assert_eq!(pull(ResizeEdge::Left, -50., 70.), at(50., 100., 450., 300.));
        assert_eq!(
            pull(ResizeEdge::BottomRight, 20., 30.),
            at(100., 100., 420., 330.)
        );
        assert_eq!(
            pull(ResizeEdge::TopLeft, 900., 900.),
            at(340., 280., 160., 120.),
            "it stops at the smallest size"
        );
        assert_eq!(
            pull(ResizeEdge::Right, 9000., 0.),
            at(100., 100., 900., 300.)
        );
    }

    #[test]
    fn a_drag_along_an_edge_is_not_a_resize() {
        let by = |x: f32, y: f32| point(px(x), px(y));
        assert!(goes_along(ResizeEdge::Top, by(8., 3.)));
        assert!(!goes_along(ResizeEdge::Top, by(3., 8.)));
        assert!(goes_along(ResizeEdge::Left, by(3., 8.)));
        assert!(!goes_along(ResizeEdge::TopLeft, by(8., 3.)));
    }

    #[test]
    fn new_layers_do_not_hide_each_other() {
        let first = new_place(&[]);
        let second = new_place(&[first]);
        assert!(second.x > first.x && second.y > first.y);
        let mut floats = vec![first, second];
        for _ in 0..20 {
            let next = new_place(&floats);
            assert!(next.x + next.w <= 1. + 1e-9);
            floats.push(next);
        }
    }

    #[test]
    fn a_floated_pane_stays_over_its_place() {
        let place = floated_place(rect(0.5, 0., 0.5, 1.));
        assert!(place.x >= 0.5 && place.x + place.w <= 1.);
        assert!((place.y - 0.15).abs() < 1e-9 && (place.h - LARGEST_SHARE).abs() < 1e-9);
    }

    #[test]
    fn capsules_line_up_from_their_corner() {
        let metrics = Metrics::new(Density::Comfortable);
        let all = |count, corner| capsules(count, corner, AREA, &metrics);
        let row = all(2, MinimizedCorner::BottomRight);
        assert_eq!(row[0].right(), px(1000.) - metrics.capsule_margin);
        assert_eq!(row[0].bottom(), px(600.) - metrics.capsule_margin);
        assert!(row[1].right() < row[0].left());
        let top = all(1, MinimizedCorner::TopLeft)[0];
        assert!(top.top() > metrics.pane_header);
        let many = all(9, MinimizedCorner::BottomLeft);
        assert!(many[8].bottom() < many[0].top(), "a second row");
        assert!(many.iter().all(|one| one.right() <= px(1000.)));
    }

    #[test]
    fn a_drop_goes_to_the_nearest_corner() {
        let near = |x: f32, y: f32| nearest_corner(point(px(x), px(y)), AREA);
        assert_eq!(near(10., 10.), MinimizedCorner::TopLeft);
        assert_eq!(near(990., 200.), MinimizedCorner::TopRight);
        assert_eq!(near(499., 301.), MinimizedCorner::BottomLeft);
        assert_eq!(near(501., 301.), MinimizedCorner::BottomRight);
    }
}
