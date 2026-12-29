//! Where a release puts things. Only numbers here.

use gpui::{Bounds, Pixels, Point, Size, point, px, size};
use rex_client::{BlockId, Toward};

/// Along the edge of the area, a pane goes beside all the others.
const RIM: Pixels = px(14.);
/// Nearer to an edge of a pane than this share of it, the place is beside the pane.
const EDGE: f32 = 0.3;

/// A place among panes.
#[derive(Clone, Debug, PartialEq)]
pub enum PaneSpot {
    Beside(BlockId, Toward),
    /// On that side of all the panes.
    Along(Toward),
    Swap(BlockId),
}

/// The place under the pointer. `held` is the carried pane, when it can swap with one of these.
/// `area` is what the panes fill, `None` in a floating window: its rim is not a place.
pub fn pane_spot(
    panes: &[(BlockId, Bounds<Pixels>)],
    area: Option<Size<Pixels>>,
    at: Point<Pixels>,
    held: Option<&BlockId>,
) -> Option<PaneSpot> {
    if let Some(area) = area.filter(|_| panes.len() > 1) {
        let (toward, distance) = nearest_edge(Bounds::new(Point::default(), area), at);
        if distance < RIM {
            return Some(PaneSpot::Along(toward));
        }
    }
    let far = |bounds: &Bounds<Pixels>| {
        let past = |at: Pixels, start: Pixels, end: Pixels| (start - at).max(at - end).max(px(0.));
        past(at.x, bounds.left(), bounds.right()) + past(at.y, bounds.top(), bounds.bottom())
    };
    let nearest = panes
        .iter()
        .min_by(|(_, one), (_, two)| far(one).as_f32().total_cmp(&far(two).as_f32()));
    let (block, bounds) = nearest?;
    if held == Some(block) {
        return None;
    }
    // In shares of the pane, so that the zones have its shape.
    let share = point(
        px((at.x - bounds.left()) / bounds.size.width),
        px((at.y - bounds.top()) / bounds.size.height),
    );
    let whole = Bounds::new(Point::default(), size(px(1.), px(1.)));
    let (toward, distance) = nearest_edge(whole, share);
    Some(match held.is_some() && distance > px(EDGE) {
        true => PaneSpot::Swap(block.clone()),
        false => PaneSpot::Beside(block.clone(), toward),
    })
}

fn nearest_edge(bounds: Bounds<Pixels>, at: Point<Pixels>) -> (Toward, Pixels) {
    let edges = [
        (Toward::Left, at.x - bounds.left()),
        (Toward::Right, bounds.right() - at.x),
        (Toward::Up, at.y - bounds.top()),
        (Toward::Down, bounds.bottom() - at.y),
    ];
    let nearer = |one: (Toward, Pixels), two: (Toward, Pixels)| match two.1 < one.1 {
        true => two,
        false => one,
    };
    edges.into_iter().reduce(nearer).expect("four edges")
}

/// The part of the area that the carried panes would take.
pub fn preview(
    spot: &PaneSpot,
    panes: &[(BlockId, Bounds<Pixels>)],
    area: Size<Pixels>,
    gap: Pixels,
) -> Option<Bounds<Pixels>> {
    let of = |block: &BlockId| {
        let found = panes.iter().find(|(id, _)| id == block);
        found.map(|(_, bounds)| *bounds)
    };
    match spot {
        PaneSpot::Swap(block) => of(block),
        PaneSpot::Beside(block, toward) => Some(half(of(block)?, *toward, gap)),
        PaneSpot::Along(toward) => Some(half(Bounds::new(Point::default(), area), *toward, gap)),
    }
}

fn half(bounds: Bounds<Pixels>, toward: Toward, gap: Pixels) -> Bounds<Pixels> {
    let Size { width, height } = bounds.size;
    let half = match toward {
        Toward::Left | Toward::Right => size((width - gap) / 2., height),
        Toward::Up | Toward::Down => size(width, (height - gap) / 2.),
    };
    let origin = match toward {
        Toward::Left | Toward::Up => bounds.origin,
        Toward::Right | Toward::Down => {
            bounds.origin + point(width - half.width, height - half.height)
        }
    };
    Bounds::new(origin, half)
}

/// A place in a row or in a column of tabs of the same length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// The place between two tabs, counted from the start.
    pub gap: usize,
    /// The tab under the pointer, when it is far from both ends of the tab.
    pub on: Option<usize>,
}

/// `at` is from the start of the first tab, and `step` from one tab to the next.
pub fn spot(at: Pixels, step: Pixels, count: usize) -> Spot {
    let place = (at / step).clamp(0., count as f32);
    let index = place as usize;
    let middle = (place.fract() - 0.5).abs() < 0.25;
    Spot {
        gap: (place.round() as usize).min(count),
        on: (middle && index < count && at > px(0.)).then_some(index),
    }
}

/// The first tab after a gap that stays: the server puts the others just before it.
pub fn before_gap<T: PartialEq + Clone>(ids: &[T], gap: usize, moved: &[T]) -> Option<T> {
    let mut after = ids.iter().skip(gap);
    after.find(|id| !moved.contains(id)).cloned()
}

/// How far a row scrolls in a frame while something is held near one of its ends.
pub fn edge_push(at: Pixels, length: Pixels) -> Pixels {
    const NEAR: Pixels = px(28.);
    const FASTEST: Pixels = px(9.);
    let push = |distance: Pixels| FASTEST * (1. - distance / NEAR).clamp(0., 1.);
    push(length - at) - push(at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panes::places::tests::at;

    /// `a` on the left, `b` above `c` on the right.
    fn panes() -> Vec<(BlockId, Bounds<Pixels>)> {
        vec![
            (BlockId::new("a"), at(0., 0., 200., 408.)),
            (BlockId::new("b"), at(208., 0., 200., 200.)),
            (BlockId::new("c"), at(208., 208., 200., 200.)),
        ]
    }

    const AREA: Size<Pixels> = size(px(408.), px(408.));

    fn spot_at(x: f32, y: f32, held: Option<&str>) -> Option<PaneSpot> {
        let held = held.map(BlockId::new);
        pane_spot(&panes(), Some(AREA), point(px(x), px(y)), held.as_ref())
    }

    fn beside(name: &str, toward: Toward) -> Option<PaneSpot> {
        Some(PaneSpot::Beside(BlockId::new(name), toward))
    }

    #[test]
    fn a_pane_has_four_edges_and_a_middle() {
        let held = Some("a");
        assert_eq!(spot_at(230., 100., held), beside("b", Toward::Left));
        assert_eq!(spot_at(300., 180., held), beside("b", Toward::Down));
        let middle = Some(PaneSpot::Swap(BlockId::new("b")));
        assert_eq!(spot_at(308., 100., held), middle);
        assert_eq!(spot_at(100., 200., held), None, "its own place");
    }

    #[test]
    fn what_cannot_swap_goes_to_the_nearest_edge() {
        assert_eq!(spot_at(290., 100., None), beside("b", Toward::Left));
        assert_eq!(spot_at(100., 300., None), beside("a", Toward::Down));
    }

    #[test]
    fn the_rim_is_beside_all_the_panes() {
        let along = |toward| Some(PaneSpot::Along(toward));
        assert_eq!(spot_at(404., 100., Some("a")), along(Toward::Right));
        assert_eq!(spot_at(100., 3., Some("a")), along(Toward::Up));
        let one = [(BlockId::new("a"), at(0., 0., 408., 408.))];
        let found = pane_spot(&one, Some(AREA), point(px(3.), px(200.)), None);
        assert_eq!(found, beside("a", Toward::Left), "alone, it is the same");
    }

    #[test]
    fn a_gap_belongs_to_the_nearest_pane() {
        assert_eq!(spot_at(202., 100., None), beside("a", Toward::Right));
        assert_eq!(spot_at(300., 206., None), beside("c", Toward::Up));
    }

    #[test]
    fn the_preview_is_the_half_on_that_side() {
        let gap = px(8.);
        let shown = |spot: PaneSpot| preview(&spot, &panes(), AREA, gap);
        let b = || BlockId::new("b");
        let right = shown(PaneSpot::Beside(b(), Toward::Right));
        assert_eq!(right, Some(at(312., 0., 96., 200.)));
        let up = shown(PaneSpot::Along(Toward::Up));
        assert_eq!(up, Some(at(0., 0., 408., 200.)));
        assert_eq!(shown(PaneSpot::Swap(b())), Some(at(208., 0., 200., 200.)));
        assert_eq!(shown(PaneSpot::Swap(BlockId::new("gone"))), None);
    }

    #[test]
    fn tabs_have_gaps_between_them() {
        let spot = |at| spot(px(at), px(100.), 3);
        assert_eq!(spot(10.), Spot { gap: 0, on: None });
        assert_eq!(
            spot(140.),
            Spot {
                gap: 1,
                on: Some(1)
            }
        );
        assert_eq!(
            spot(160.),
            Spot {
                gap: 2,
                on: Some(1)
            }
        );
        assert_eq!(spot(900.), Spot { gap: 3, on: None });
        assert_eq!(spot(-50.), Spot { gap: 0, on: None });
    }

    #[test]
    fn several_tabs_go_before_one_that_stays() {
        let ids = ["a", "b", "c", "d"];
        assert_eq!(before_gap(&ids, 1, &["b", "c"]), Some("d"));
        assert_eq!(before_gap(&ids, 1, &["a"]), Some("b"));
        assert_eq!(before_gap(&ids, 3, &["d"]), None);
        assert_eq!(before_gap(&ids, 4, &["a"]), None);
    }

    #[test]
    fn a_row_scrolls_only_near_its_ends() {
        assert_eq!(edge_push(px(200.), px(400.)), px(0.));
        assert!(edge_push(px(5.), px(400.)) < px(0.));
        assert!(edge_push(px(395.), px(400.)) > px(0.));
        let past = edge_push(px(600.), px(400.));
        assert_eq!(past, edge_push(px(400.), px(400.)), "no faster further");
    }
}
