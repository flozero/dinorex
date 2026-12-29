//! The layout tree: the same edits the server makes, done here so the screen does not wait.

use std::cmp::Ordering;

use crate::ids::*;
use crate::view::{Content, Direction, Node, Rect, Side, Split};

/// Where focus goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toward {
    Left,
    Right,
    Up,
    Down,
}

/// Where a pane goes: beside `anchor`, which is a block or a split.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub anchor: Anchor,
    pub direction: Direction,
    pub side: Side,
    /// The share of the left or top part.
    pub ratio: f64,
}

/// What a new pane goes beside. Beside a split, it goes along everything in that split.
#[derive(Clone, Debug, PartialEq)]
pub enum Anchor {
    Block(BlockId),
    Split(SplitId),
}

impl Node {
    pub(crate) fn leaf(block: BlockId) -> Node {
        Node {
            rect: Rect::FULL,
            content: Content::Block(block),
        }
    }

    /// The blocks in layout order: left before right, top before bottom.
    pub fn blocks(&self) -> Vec<&BlockId> {
        match &self.content {
            Content::Block(block) => vec![block],
            Content::Split(split) => {
                let mut blocks = split.before.blocks();
                blocks.extend(split.after.blocks());
                blocks
            }
        }
    }

    pub fn split(&self, id: &SplitId) -> Option<&Split> {
        let Content::Split(split) = &self.content else {
            return None;
        };
        if split.id == *id {
            return Some(split);
        }
        split.before.split(id).or_else(|| split.after.split(id))
    }

    pub fn rect_of(&self, block: &BlockId) -> Option<Rect> {
        match &self.content {
            Content::Block(id) => (id == block).then_some(self.rect),
            Content::Split(split) => split
                .before
                .rect_of(block)
                .or_else(|| split.after.rect_of(block)),
        }
    }

    /// Gives the node this place and shares it between everything under it.
    pub(crate) fn lay_out(&mut self, rect: Rect) {
        self.rect = rect;
        if let Content::Split(split) = &mut self.content {
            let (before, after) = divide(rect, split.direction, split.ratio);
            split.before.lay_out(before);
            split.after.lay_out(after);
        }
    }

    /// The node at `anchor`.
    pub(crate) fn find_mut(&mut self, anchor: &Anchor) -> Option<&mut Node> {
        if self.is(anchor) {
            return Some(self);
        }
        let Content::Split(split) = &mut self.content else {
            return None;
        };
        match split.before.find_mut(anchor) {
            Some(node) => Some(node),
            None => split.after.find_mut(anchor),
        }
    }

    pub(crate) fn is(&self, anchor: &Anchor) -> bool {
        match (&self.content, anchor) {
            (Content::Block(block), Anchor::Block(id)) => block == id,
            (Content::Split(split), Anchor::Split(id)) => split.id == *id,
            _ => false,
        }
    }

    /// Puts `new` beside the anchor. False when the anchor is not here.
    pub(crate) fn insert(&mut self, place: &Place, id: SplitId, new: Node) -> bool {
        let Some(node) = self.find_mut(&place.anchor) else {
            return false;
        };
        let old = node.clone();
        let (before, after) = match place.side {
            Side::Before => (new, old),
            Side::After => (old, new),
        };
        node.content = Content::Split(Box::new(Split {
            id,
            direction: place.direction,
            ratio: place.ratio,
            before,
            after,
        }));
        true
    }

    /// The tree without this block: its sibling takes the space. `None` when nothing is left.
    pub(crate) fn without(self, block: &BlockId) -> Option<Node> {
        let rect = self.rect;
        match self.content {
            Content::Block(ref id) => (id != block).then_some(self),
            Content::Split(split) => {
                let Split {
                    id,
                    direction,
                    ratio,
                    before,
                    after,
                } = *split;
                match (before.without(block), after.without(block)) {
                    (Some(before), Some(after)) => Some(Node {
                        rect,
                        content: Content::Split(Box::new(Split {
                            id,
                            direction,
                            ratio,
                            before,
                            after,
                        })),
                    }),
                    (Some(rest), None) | (None, Some(rest)) => Some(rest),
                    (None, None) => None,
                }
            }
        }
    }

    pub(crate) fn set_ratio(&mut self, id: &SplitId, ratio: f64) {
        if let Some(node) = self.find_mut(&Anchor::Split(id.clone()))
            && let Content::Split(split) = &mut node.content
        {
            split.ratio = ratio;
        }
    }

    /// Changes the id of every block for which `rename` gives another one.
    pub(crate) fn rename(&mut self, rename: &impl Fn(&BlockId) -> Option<BlockId>) {
        match &mut self.content {
            Content::Block(block) => {
                if let Some(other) = rename(block) {
                    *block = other;
                }
            }
            Content::Split(split) => {
                split.before.rename(rename);
                split.after.rename(rename);
            }
        }
    }
}

fn divide(rect: Rect, direction: Direction, ratio: f64) -> (Rect, Rect) {
    let Rect { x, y, w, h } = rect;
    match direction {
        Direction::Horizontal => {
            let left = w * ratio;
            (
                Rect { w: left, ..rect },
                Rect {
                    x: x + left,
                    w: w - left,
                    ..rect
                },
            )
        }
        Direction::Vertical => {
            let top = h * ratio;
            (
                Rect { h: top, ..rect },
                Rect {
                    y: y + top,
                    h: h - top,
                    ..rect
                },
            )
        }
    }
}

/// The block to go to from `from`. One that shares that edge comes first: when several do, the one
/// focused last wins, then the one closest to the top left corner of `from`. Floating blocks can
/// also lie further that way: then the nearest one of the same rows or columns wins, then of the
/// others. `recent` is oldest first, and `panes` goes from back to front.
pub(crate) fn neighbour(
    panes: &[(BlockId, Rect)],
    from: &BlockId,
    toward: Toward,
    recent: &[BlockId],
) -> Option<BlockId> {
    let (_, start) = panes.iter().find(|(id, _)| id == from)?;
    let ways = ways(panes, from, start, toward, recent);
    best(ways.iter().filter(|way| way.shares_edge()))
        .or_else(|| best(ways.iter().filter(|way| way.gap > -CLOSE)))
}

/// Where focus goes on when `from` is at the edge of the window: across the opposite edge.
pub(crate) fn opposite(
    panes: &[(BlockId, Rect)],
    from: &BlockId,
    toward: Toward,
    recent: &[BlockId],
) -> Option<BlockId> {
    let (_, start) = panes.iter().find(|(id, _)| id == from)?;
    let outside = match toward {
        Toward::Left => Rect { x: 1.0, ..*start },
        Toward::Right => Rect {
            x: -start.w,
            ..*start
        },
        Toward::Up => Rect { y: 1.0, ..*start },
        Toward::Down => Rect {
            y: -start.h,
            ..*start
        },
    };
    let ways = ways(panes, from, &outside, toward, recent);
    best(ways.iter().filter(|way| way.shares_edge()))
        .or_else(|| best(ways.iter().filter(|way| way.gap > -CLOSE && way.is_level)))
}

/// How another block lies from the one that has focus.
struct Way<'a> {
    block: &'a BlockId,
    /// From edge to edge. Negative when they overlap.
    gap: f64,
    /// Whether they have some rows in common, or columns when it goes up or down.
    is_level: bool,
    /// The place in the blocks used last. The highest is the last one.
    used: Option<usize>,
    /// Between their left or top ends.
    shift: f64,
}

impl Way<'_> {
    fn shares_edge(&self) -> bool {
        self.is_level && self.gap.abs() < CLOSE
    }

    fn order(&self, other: &Self) -> Ordering {
        (other.is_level.cmp(&self.is_level))
            .then(order(self.gap, other.gap))
            .then(other.used.cmp(&self.used))
            .then(order(self.shift, other.shift))
    }
}

/// The other blocks, from front to back: the first of two equal ones wins.
fn ways<'a>(
    panes: &'a [(BlockId, Rect)],
    from: &BlockId,
    start: &Rect,
    toward: Toward,
    recent: &[BlockId],
) -> Vec<Way<'a>> {
    let mut ways = Vec::new();
    for (block, rect) in panes.iter().rev() {
        if block == from {
            continue;
        }
        let rows = (start.y + start.h).min(rect.y + rect.h) - start.y.max(rect.y);
        let columns = (start.x + start.w).min(rect.x + rect.w) - start.x.max(rect.x);
        let (gap, common, shift) = match toward {
            Toward::Left => (start.x - rect.x - rect.w, rows, start.y - rect.y),
            Toward::Right => (rect.x - start.x - start.w, rows, start.y - rect.y),
            Toward::Up => (start.y - rect.y - rect.h, columns, start.x - rect.x),
            Toward::Down => (rect.y - start.y - start.h, columns, start.x - rect.x),
        };
        ways.push(Way {
            block,
            gap,
            is_level: common > CLOSE,
            used: recent.iter().rposition(|other| other == block),
            shift: shift.abs(),
        });
    }
    ways
}

fn best<'a>(ways: impl Iterator<Item = &'a Way<'a>>) -> Option<BlockId> {
    ways.min_by(|one, other| one.order(other))
        .map(|way| way.block.clone())
}

const CLOSE: f64 = 1e-6;

fn order(one: f64, other: f64) -> Ordering {
    match (one - other).abs() < CLOSE {
        true => Ordering::Equal,
        false => one.total_cmp(&other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(name: &str) -> BlockId {
        BlockId::new(name)
    }

    fn beside(anchor: &str, direction: Direction, side: Side, ratio: f64) -> Place {
        Place {
            anchor: Anchor::Block(block(anchor)),
            direction,
            side,
            ratio,
        }
    }

    /// `a` on the left, `b` above `c` on the right.
    fn three() -> Node {
        let mut node = Node::leaf(block("a"));
        let right = beside("a", Direction::Horizontal, Side::After, 0.25);
        assert!(node.insert(&right, SplitId::new("s1"), Node::leaf(block("b"))));
        let below = beside("b", Direction::Vertical, Side::After, 0.5);
        assert!(node.insert(&below, SplitId::new("s2"), Node::leaf(block("c"))));
        node.lay_out(Rect::FULL);
        node
    }

    fn panes(node: &Node) -> Vec<(BlockId, Rect)> {
        let mut panes = Vec::new();
        for id in node.blocks() {
            panes.push((id.clone(), node.rect_of(id).unwrap()));
        }
        panes
    }

    #[test]
    fn splits_share_the_space() {
        let node = three();
        assert_eq!(node.blocks(), [&block("a"), &block("b"), &block("c")]);
        assert_eq!(
            node.rect_of(&block("a")),
            Some([0.0, 0.0, 0.25, 1.0].into())
        );
        assert_eq!(
            node.rect_of(&block("c")),
            Some([0.25, 0.5, 0.75, 0.5].into())
        );
    }

    #[test]
    fn inserting_before_a_split_goes_along_all_of_it() {
        let mut node = three();
        let place = Place {
            anchor: Anchor::Split(SplitId::new("s1")),
            direction: Direction::Vertical,
            side: Side::Before,
            ratio: 0.5,
        };
        assert!(node.insert(&place, SplitId::new("s3"), Node::leaf(block("top"))));
        node.lay_out(Rect::FULL);
        assert_eq!(
            node.rect_of(&block("top")),
            Some([0.0, 0.0, 1.0, 0.5].into())
        );
        assert_eq!(
            node.rect_of(&block("a")),
            Some([0.0, 0.5, 0.25, 0.5].into())
        );
    }

    #[test]
    fn removing_gives_the_space_to_the_sibling() {
        let mut node = three().without(&block("b")).unwrap();
        node.lay_out(Rect::FULL);
        assert_eq!(
            node.rect_of(&block("c")),
            Some([0.25, 0.0, 0.75, 1.0].into())
        );
        let node = node.without(&block("a")).unwrap();
        assert_eq!(node.without(&block("c")), None);
    }

    #[test]
    fn an_unknown_anchor_changes_nothing() {
        let mut node = three();
        let place = beside("gone", Direction::Vertical, Side::After, 0.5);
        assert!(!node.insert(&place, SplitId::new("s3"), Node::leaf(block("d"))));
        assert_eq!(node, three());
    }

    #[test]
    fn focus_goes_only_to_a_pane_that_shares_the_edge() {
        let panes = panes(&three());
        let go = |from: &str, toward| neighbour(&panes, &block(from), toward, &[]);
        assert_eq!(go("a", Toward::Right), Some(block("b")));
        assert_eq!(go("b", Toward::Down), Some(block("c")));
        assert_eq!(go("c", Toward::Left), Some(block("a")));
        assert_eq!(go("a", Toward::Left), None);
        assert_eq!(go("a", Toward::Up), None);
    }

    #[test]
    fn focus_reaches_floating_panes_that_share_no_edge() {
        let mut panes = panes(&three());
        let mut float = |name: &str, rect: [f64; 4]| panes.push((block(name), rect.into()));
        float("near", [0.5, 0.2, 0.1, 0.2]);
        float("far", [0.7, 0.3, 0.2, 0.2]);
        float("low", [0.65, 0.7, 0.2, 0.2]);
        let go = |from: &str, toward| neighbour(&panes, &block(from), toward, &[]);
        // `low` is nearer, but `far` has rows in common.
        assert_eq!(go("near", Toward::Right), Some(block("far")));
        assert_eq!(go("far", Toward::Right), None);
        assert_eq!(go("near", Toward::Left), Some(block("a")));
        assert_eq!(go("near", Toward::Down), Some(block("c")));
        assert_eq!(go("low", Toward::Up), Some(block("far")));
        // The tiled neighbour comes first.
        assert_eq!(go("a", Toward::Right), Some(block("b")));
    }

    #[test]
    fn focus_goes_on_from_the_opposite_edge() {
        let panes = panes(&three());
        let go = |from: &str, toward| opposite(&panes, &block(from), toward, &[]);
        assert_eq!(go("a", Toward::Left), Some(block("b")));
        assert_eq!(go("c", Toward::Right), Some(block("a")));
        assert_eq!(go("c", Toward::Down), Some(block("b")));
        assert_eq!(go("a", Toward::Up), None);
    }

    #[test]
    fn focus_prefers_the_pane_used_last() {
        let recent = [block("b"), block("c"), block("a")];
        let to = neighbour(&panes(&three()), &block("a"), Toward::Right, &recent);
        assert_eq!(to, Some(block("c")));
    }
}
