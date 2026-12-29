//! Where the panes and the dividers of a layout go, in points.

use dinorex_ui::Metrics;
use gpui::{Bounds, Pixels, Point, Size, point, px, size};
use rex_client::{BlockId, Content, Direction, Node, Split, SplitId};

/// How close to the middle a divider snaps to it.
const SNAP: Pixels = px(6.);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sizes {
    pub gap: Pixels,
    pub min: Size<Pixels>,
}

impl Sizes {
    /// For a layout as small as it gets.
    pub const NONE: Self = Self {
        gap: px(0.),
        min: size(px(0.), px(0.)),
    };
}

impl From<Metrics> for Sizes {
    fn from(metrics: Metrics) -> Self {
        Self {
            gap: metrics.pane_gap,
            min: metrics.pane_min,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Divider {
    pub split: SplitId,
    pub direction: Direction,
    /// Everything the split shares.
    pub area: Bounds<Pixels>,
    /// The space between the two parts.
    pub gap: Bounds<Pixels>,
    /// The smallest sizes of the two parts, along the split.
    min: (Pixels, Pixels),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Places {
    /// In layout order.
    pub panes: Vec<(BlockId, Bounds<Pixels>)>,
    pub dividers: Vec<Divider>,
}

impl Places {
    pub fn new(layout: &Node, area: Size<Pixels>, sizes: Sizes) -> Self {
        let mut places = Self::default();
        places.add(layout, Bounds::new(Point::default(), area), sizes);
        places
    }

    /// The same places, from this point.
    pub fn from(mut self, origin: Point<Pixels>) -> Self {
        for (_, pane) in &mut self.panes {
            pane.origin += origin;
        }
        for divider in &mut self.dividers {
            divider.area.origin += origin;
            divider.gap.origin += origin;
        }
        self
    }

    pub fn of(&self, block: &BlockId) -> Option<Bounds<Pixels>> {
        let (_, bounds) = self.panes.iter().find(|(id, _)| id == block)?;
        Some(*bounds)
    }

    fn add(&mut self, node: &Node, area: Bounds<Pixels>, sizes: Sizes) {
        let split = match &node.content {
            Content::Block(block) => return self.panes.push((block.clone(), area)),
            Content::Split(split) => split,
        };
        let direction = split.direction;
        let min = (
            along(smallest(&split.before, sizes), direction),
            along(smallest(&split.after, sizes), direction),
        );
        let room = (along(area.size, direction) - sizes.gap).max(px(0.));
        let share = within((room * split.ratio as f32).round(), room, min);
        let (before, rest) = cut(area, direction, share);
        let (gap, after) = cut(rest, direction, sizes.gap);
        self.dividers.push(Divider {
            split: split.id.clone(),
            direction,
            area,
            gap,
            min,
        });
        self.add(&split.before, before, sizes);
        self.add(&split.after, after, sizes);
    }
}

impl Divider {
    /// The ratio that puts the start of the gap at this place, with the smallest sizes kept.
    pub fn ratio_at(&self, start: Pixels) -> f64 {
        let room = self.room();
        let before = within(start - self.start(), room, self.min);
        let middle = room / 2.;
        let snaps = (before - middle).abs() <= SNAP && within(middle, room, self.min) == middle;
        match snaps {
            true => 0.5,
            false => f64::from(before / room.max(px(1.))),
        }
    }

    /// The ratio after a move by this share of the split.
    pub fn moved_by(&self, share: f32) -> f64 {
        let room = self.room();
        let before = position(self.gap.origin, self.direction) - self.start() + room * share;
        f64::from(within(before, room, self.min) / room.max(px(1.)))
    }

    fn start(&self) -> Pixels {
        position(self.area.origin, self.direction)
    }

    fn room(&self) -> Pixels {
        along(self.area.size, self.direction) - along(self.gap.size, self.direction)
    }
}

/// The split that a move of this pane's edge changes: the innermost one in that direction.
pub fn split_around<'a>(
    layout: &'a Node,
    block: &BlockId,
    direction: Direction,
) -> Option<&'a Split> {
    let Content::Split(split) = &layout.content else {
        return None;
    };
    let part = [&split.before, &split.after]
        .into_iter()
        .find(|part| part.blocks().contains(&block))?;
    split_around(part, block, direction).or((split.direction == direction).then_some(split))
}

/// The ratio of each split for which the panes in a row, or in a column, have the same size.
pub fn even_ratios(layout: &Node) -> Vec<(SplitId, f64)> {
    let Content::Split(split) = &layout.content else {
        return Vec::new();
    };
    let before = count_along(&split.before, split.direction) as f64;
    let after = count_along(&split.after, split.direction) as f64;
    let mut ratios = vec![(split.id.clone(), before / (before + after))];
    ratios.extend(even_ratios(&split.before));
    ratios.extend(even_ratios(&split.after));
    ratios
}

/// How many panes a part has in this direction. A split the other way counts as one.
fn count_along(node: &Node, direction: Direction) -> usize {
    match &node.content {
        Content::Split(split) if split.direction == direction => {
            count_along(&split.before, direction) + count_along(&split.after, direction)
        }
        _ => 1,
    }
}

fn smallest(node: &Node, sizes: Sizes) -> Size<Pixels> {
    let Content::Split(split) = &node.content else {
        return sizes.min;
    };
    let (before, after) = (
        smallest(&split.before, sizes),
        smallest(&split.after, sizes),
    );
    match split.direction {
        Direction::Horizontal => size(
            before.width + sizes.gap + after.width,
            before.height.max(after.height),
        ),
        Direction::Vertical => size(
            before.width.max(after.width),
            before.height + sizes.gap + after.height,
        ),
    }
}

/// Keeps both parts at their smallest size or more, when the room is large enough for that.
fn within(before: Pixels, room: Pixels, (min_before, min_after): (Pixels, Pixels)) -> Pixels {
    if min_before + min_after > room {
        return before.clamp(px(0.), room.max(px(0.)));
    }
    // Not `clamp`: it panics when a rounding makes the end smaller than the start.
    before.min(room - min_after).max(min_before)
}

fn cut(area: Bounds<Pixels>, direction: Direction, at: Pixels) -> (Bounds<Pixels>, Bounds<Pixels>) {
    let Size { width, height } = area.size;
    match direction {
        Direction::Horizontal => {
            let at = at.min(width);
            (
                Bounds::new(area.origin, size(at, height)),
                Bounds::new(area.origin + point(at, px(0.)), size(width - at, height)),
            )
        }
        Direction::Vertical => {
            let at = at.min(height);
            (
                Bounds::new(area.origin, size(width, at)),
                Bounds::new(area.origin + point(px(0.), at), size(width, height - at)),
            )
        }
    }
}

fn along(size: Size<Pixels>, direction: Direction) -> Pixels {
    match direction {
        Direction::Horizontal => size.width,
        Direction::Vertical => size.height,
    }
}

pub fn position(point: Point<Pixels>, direction: Direction) -> Pixels {
    match direction {
        Direction::Horizontal => point.x,
        Direction::Vertical => point.y,
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use rex_client::Rect;

    const SIZES: Sizes = Sizes {
        gap: px(8.),
        min: size(px(20.), px(10.)),
    };

    pub fn block(name: &str) -> Node {
        Node {
            rect: Rect::FULL,
            content: Content::Block(BlockId::new(name)),
        }
    }

    pub fn split(id: &str, direction: Direction, ratio: f64, before: Node, after: Node) -> Node {
        let split = Split {
            id: SplitId::new(id),
            direction,
            ratio,
            before,
            after,
        };
        Node {
            rect: Rect::FULL,
            content: Content::Split(split.into()),
        }
    }

    /// `a` on the left, `b` above `c` on the right.
    pub fn three() -> Node {
        let right = split("right", Direction::Vertical, 0.25, block("b"), block("c"));
        split("all", Direction::Horizontal, 0.5, block("a"), right)
    }

    pub fn at(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    #[test]
    fn splits_share_the_area_around_the_gap() {
        let places = Places::new(&three(), size(px(208.), px(108.)), SIZES);
        assert_eq!(
            places.panes,
            [
                (BlockId::new("a"), at(0., 0., 100., 108.)),
                (BlockId::new("b"), at(108., 0., 100., 25.)),
                (BlockId::new("c"), at(108., 33., 100., 75.)),
            ]
        );
        let gaps: Vec<_> = places.dividers.iter().map(|divider| divider.gap).collect();
        assert_eq!(gaps, [at(100., 0., 8., 108.), at(108., 25., 100., 8.)]);
    }

    #[test]
    fn small_panes_keep_their_smallest_size_if_there_is_room() {
        let layout = split("all", Direction::Horizontal, 0.01, block("a"), block("b"));
        let width = |total| {
            let places = Places::new(&layout, size(px(total), px(50.)), SIZES);
            places.panes[0].1.size.width
        };
        assert_eq!(width(108.), px(20.));
        assert_eq!(width(38.), px(0.));
    }

    #[test]
    fn a_dragged_divider_stops_at_the_smallest_sizes_and_snaps_to_the_middle() {
        let places = Places::new(&three(), size(px(208.), px(108.)), SIZES);
        let divider = &places.dividers[0];
        for (start, ratio) in [(150., 0.75), (-50., 0.1), (500., 0.9), (104., 0.5)] {
            let found = divider.ratio_at(px(start));
            assert!((found - ratio).abs() < 1e-6, "{start}: {found}");
        }
        // A quarter and 5%.
        assert!((places.dividers[1].moved_by(0.05) - 0.3).abs() < 1e-6);
    }

    #[test]
    fn the_innermost_split_moves() {
        let layout = three();
        let around = |name, direction| {
            split_around(&layout, &BlockId::new(name), direction).map(|split| split.id.as_str())
        };
        assert_eq!(around("b", Direction::Vertical), Some("right"));
        assert_eq!(around("b", Direction::Horizontal), Some("all"));
        assert_eq!(around("a", Direction::Vertical), None);
    }

    #[test]
    fn balance_counts_the_panes_in_a_row() {
        let two = split("two", Direction::Horizontal, 0.9, block("b"), block("c"));
        let row = split("row", Direction::Horizontal, 0.5, block("a"), two);
        let layout = split("all", Direction::Vertical, 0.2, row, block("d"));
        let ratios = even_ratios(&layout);
        let expected = [("all", 0.5), ("row", 1. / 3.), ("two", 0.5)];
        assert_eq!(
            ratios,
            expected.map(|(id, ratio)| (SplitId::new(id), ratio))
        );
    }
}
