//! Where panes and windows were, to put them back.

use crate::ids::*;
use crate::layout::{Anchor, Place};
use crate::view::{Block, Content, Node, Rect, Session, Side, Window};
use crate::{Error, Result};

/// Where a block was.
pub struct Origin {
    pub window: Window,
    pub pane: Block,
    pub next: Option<WindowId>,
    pub home: Home,
    floats: bool,
}

pub enum Home {
    /// Alone in its window: the window goes with it.
    Alone,
    Beside(Place),
    /// Alone in a layer of a window that has others. `other` is a block of that window.
    Layer {
        other: BlockId,
        bounds: Rect,
    },
}

impl Origin {
    pub fn of(session: &Session, block: &BlockId) -> Result<Self> {
        let window = session.window_of(block).ok_or(Error::Unknown("block"))?;
        let pane = window.block(block).ok_or(Error::Unknown("block"))?;
        Ok(Self {
            window: window.clone(),
            pane: pane.clone(),
            next: next_window(session, &window.id),
            home: home(window, block)?,
            floats: window.floats(block),
        })
    }

    /// Whether its window has nothing else, and needs no change to be only for it.
    pub fn is_alone(&self) -> bool {
        matches!(self.home, Home::Alone) && !self.floats
    }
}

fn home(window: &Window, block: &BlockId) -> Result<Home> {
    // The layout comes first: a pane beside a floating one floats too.
    let Some(other) = window.blocks().find(|other| other.id != *block) else {
        return Ok(Home::Alone);
    };
    let mut layers = window.layers.iter();
    let layer = layers.find(|layer| layer.contains(block));
    let layer = layer.ok_or(Error::Unknown("block"))?;
    let place = layer
        .layout
        .as_ref()
        .and_then(|layout| place_of(layout, block));
    Ok(match place {
        Some(place) => Home::Beside(place),
        None => Home::Layer {
            other: other.id.clone(),
            bounds: layer.bounds,
        },
    })
}

pub fn next_window(session: &Session, id: &WindowId) -> Option<WindowId> {
    let mut windows = session.windows.iter().map(|window| &window.id);
    windows.find(|window| *window == id)?;
    windows.next().cloned()
}

pub fn first(node: &Node) -> &BlockId {
    match &node.content {
        Content::Block(block) => block,
        Content::Split(split) => first(&split.before),
    }
}

/// The place of a block, from what shares its split.
fn place_of(node: &Node, block: &BlockId) -> Option<Place> {
    let Content::Split(split) = &node.content else {
        return None;
    };
    let anchor = |node: &Node| match &node.content {
        Content::Block(block) => Anchor::Block(block.clone()),
        Content::Split(split) => Anchor::Split(split.id.clone()),
    };
    let place = |other: &Node, side| Place {
        anchor: anchor(other),
        direction: split.direction,
        side,
        ratio: split.ratio,
    };
    let is = Anchor::Block(block.clone());
    if split.before.is(&is) {
        return Some(place(&split.after, Side::Before));
    }
    if split.after.is(&is) {
        return Some(place(&split.before, Side::After));
    }
    place_of(&split.before, block).or_else(|| place_of(&split.after, block))
}

/// The moves that build this layout again around its first block.
pub fn rebuild(node: &Node) -> Vec<(BlockId, Place)> {
    let Content::Split(split) = &node.content else {
        return Vec::new();
    };
    // At that time the first block has all the space of the part before.
    let place = Place {
        anchor: Anchor::Block(first(&split.before).clone()),
        direction: split.direction,
        side: Side::After,
        ratio: split.ratio,
    };
    let mut moves = vec![(first(&split.after).clone(), place)];
    moves.extend(rebuild(&split.before));
    moves.extend(rebuild(&split.after));
    moves
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::Direction;

    /// `a` on the left, `b` above `c` on the right.
    fn three() -> Node {
        let mut node = Node::leaf(BlockId::new("a"));
        for (id, anchor, direction, ratio) in [
            ("b", "a", Direction::Horizontal, 0.25),
            ("c", "b", Direction::Vertical, 0.6),
        ] {
            let place = beside(anchor, direction, Side::After, ratio);
            node.insert(&place, SplitId::new(id), Node::leaf(BlockId::new(id)));
        }
        node.lay_out(Rect::FULL);
        node
    }

    fn beside(anchor: &str, direction: Direction, side: Side, ratio: f64) -> Place {
        Place {
            anchor: Anchor::Block(BlockId::new(anchor)),
            direction,
            side,
            ratio,
        }
    }

    #[test]
    fn a_layout_is_built_again() {
        let mut built = Node::leaf(first(&three()).clone());
        for (block, place) in rebuild(&three()) {
            let id = SplitId::new(block.as_str());
            assert!(built.insert(&place, id, Node::leaf(block)));
        }
        built.lay_out(Rect::FULL);
        assert_eq!(built, three());
    }

    #[test]
    fn a_block_remembers_its_place() {
        for name in ["a", "b", "c"] {
            let block = BlockId::new(name);
            let place = place_of(&three(), &block).unwrap();
            let mut without = three().without(&block).unwrap();
            assert!(without.insert(&place, SplitId::new("new"), Node::leaf(block.clone())));
            without.lay_out(Rect::FULL);
            assert_eq!(without.rect_of(&block), three().rect_of(&block), "{name}");
        }
        assert_eq!(
            place_of(&Node::leaf(BlockId::new("a")), &BlockId::new("a")),
            None
        );
    }
}
