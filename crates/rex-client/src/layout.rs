//! The layout tree: the same edits the server makes, done here so the screen does not wait.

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
pub(crate) struct Place {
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

/// The block across the given edge of `from`. When several share that edge, the one focused last
/// wins, then the one closest to the top left corner of `from`. `recent` is oldest first.
pub(crate) fn neighbour(
    panes: &[(BlockId, Rect)],
    from: &BlockId,
    toward: Toward,
    recent: &[BlockId],
) -> Option<BlockId> {
    let (_, start) = panes.iter().find(|(id, _)| id == from)?;
    across(panes, from, start, toward, recent)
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
    across(panes, from, &outside, toward, recent)
}

fn across(
    panes: &[(BlockId, Rect)],
    from: &BlockId,
    start: &Rect,
    toward: Toward,
    recent: &[BlockId],
) -> Option<BlockId> {
    let mut best: Option<(&BlockId, Option<usize>, f64)> = None;
    for (id, rect) in panes {
        if id == from || !shares_edge(start, rect, toward) {
            continue;
        }
        let used = recent.iter().rposition(|other| other == id);
        let distance = match toward {
            Toward::Left | Toward::Right => (rect.y - start.y).abs(),
            Toward::Up | Toward::Down => (rect.x - start.x).abs(),
        };
        let better = match best {
            None => true,
            Some((_, best_used, best_distance)) => {
                used > best_used || (used == best_used && distance < best_distance)
            }
        };
        if better {
            best = Some((id, used, distance));
        }
    }
    best.map(|(id, _, _)| id.clone())
}

fn shares_edge(from: &Rect, to: &Rect, toward: Toward) -> bool {
    const CLOSE: f64 = 1e-6;
    let touches = match toward {
        Toward::Left => to.x + to.w - from.x,
        Toward::Right => from.x + from.w - to.x,
        Toward::Up => to.y + to.h - from.y,
        Toward::Down => from.y + from.h - to.y,
    };
    let overlap = match toward {
        Toward::Left | Toward::Right => (from.y + from.h).min(to.y + to.h) - from.y.max(to.y),
        Toward::Up | Toward::Down => (from.x + from.w).min(to.x + to.w) - from.x.max(to.x),
    };
    touches.abs() < CLOSE && overlap > CLOSE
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
