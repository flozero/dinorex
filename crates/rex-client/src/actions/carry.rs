//! Carrying panes and windows further than one request of the server can. When it refuses a part,
//! everything goes back where it was.

use std::time::Duration;

use serde_json::json;

use crate::ids::*;
use crate::layout::{Anchor, Place};
use crate::rex::Rex;
use crate::spec::{BlockSpec, NewSplit};
use crate::view::{Content, Direction, Node, Session, Side, Window};
use crate::{Error, Result};

impl Rex {
    /// Moves windows, in this order, just before another one or to the end. `to` can be another
    /// session: see `transfer_window`. With `focus`, the last one becomes active.
    pub fn carry_windows(
        &self,
        from: &SessionId,
        windows: &[WindowId],
        to: &SessionId,
        before: Option<&WindowId>,
        focus: bool,
    ) -> Result<()> {
        self.chained([from, to], |chain| {
            for window in windows {
                match from == to {
                    true => chain.move_window(from, window, before)?,
                    false => chain.transfer_window(from, window, to, before, focus)?,
                }
            }
            if let (Some(last), true) = (windows.last(), focus && from == to) {
                chain.focus_window(to, last)?;
            }
            Ok(())
        })
    }

    /// Moves a pane to a window of its own, just before another one or at the end. Returns the
    /// id of that window, which can be pending.
    pub fn carry_block_out(
        &self,
        from: &SessionId,
        block: &BlockId,
        to: &SessionId,
        before: Option<&WindowId>,
        focus: bool,
    ) -> Result<WindowId> {
        let block = &self.known(block);
        let origin = Origin::of(&*self.session(from)?, block)?;
        self.chained([from, to], |chain| {
            let window = chain.take_out(from, block, &origin, focus)?;
            match from == to {
                true if before.is_some() || origin.place.is_none() => {
                    chain.move_window(from, &window, before)?;
                }
                true => {}
                false => chain.transfer_window(from, &window, to, before, focus)?,
            }
            chain.repair().put_back(from, block, &origin)?;
            Ok(window)
        })
    }

    /// Moves a pane to a place among the panes of a window, which can be in another session.
    pub fn carry_block(
        &self,
        from: &SessionId,
        block: &BlockId,
        to: &SessionId,
        place: &Place,
    ) -> Result<()> {
        let block = &self.known(block);
        let origin = Origin::of(&*self.session(from)?, block)?;
        self.chained([from, to], |chain| {
            if from == to {
                chain.put(to, block, place)?;
                return chain.focus_block(to, block);
            }
            let window = chain.take_out(from, block, &origin, false)?;
            chain.transfer_window(from, &window, to, None, false)?;
            chain.put(to, block, place)?;
            chain.focus_block(to, block)?;
            let repair = chain.repair();
            repair.transfer_back(to, &window, from, origin.next.as_ref())?;
            repair.put_back(from, block, &origin)
        })
    }

    /// Moves every pane of these windows to a place among the panes of another window, which can
    /// be in another session. Each window keeps its layout, and they come in this order.
    pub fn carry_windows_into(
        &self,
        from: &SessionId,
        windows: &[WindowId],
        to: &SessionId,
        place: &Place,
    ) -> Result<()> {
        let view = self.session(from)?;
        self.chained([from, to], |chain| {
            let mut moved = Vec::new();
            for window in windows {
                let found = view.window(window).ok_or(Error::Unknown("window"))?;
                moved.push((found, next_window(&view, window)));
                if from != to {
                    chain.transfer_window(from, window, to, None, false)?;
                }
            }
            // Each one goes next to the anchor, and pushes the ones before it away.
            let mut order: Vec<_> = moved.iter().collect();
            if place.side == Side::After {
                order.reverse();
            }
            for (window, _) in order {
                chain.put_window(to, window, place)?;
            }
            let last = moved.last();
            if let Some(focused) = last.and_then(|(window, _)| window.focused_block.as_ref()) {
                chain.focus_block(to, focused)?;
            }
            if from != to {
                for (window, next) in moved.iter().rev() {
                    chain
                        .repair()
                        .transfer_back(to, &window.id, from, next.as_ref())?;
                }
            }
            Ok(())
        })
    }

    fn put_window(&self, session: &SessionId, window: &Window, place: &Place) -> Result<()> {
        let layer = window.tiled().ok_or(Error::Unknown("window"))?;
        let layout = layer.layout.as_ref().ok_or(Error::Unknown("window"))?;
        self.put(session, first(layout), place)?;
        for (block, place) in rebuild(layout) {
            self.put(session, &block, &place)?;
        }
        // The floating panes have no place in a layout: they become a part of it.
        for block in window.blocks() {
            if !layout.blocks().contains(&&block.id) {
                self.put(session, &block.id, place)?;
            }
        }
        Ok(())
    }

    /// Moves a block to a place in a window of its session.
    fn put(&self, session: &SessionId, block: &BlockId, place: &Place) -> Result<()> {
        let Place {
            anchor,
            direction,
            side,
            ratio,
        } = place;
        let beside = match anchor {
            Anchor::Block(beside) => {
                return self.move_block_sharing(session, block, beside, *direction, *side, *ratio);
            }
            // The server only moves a block beside a block: a stand-in opens the place.
            Anchor::Split(_) => self.split(
                session,
                &NewSplit {
                    anchor: anchor.clone(),
                    direction: *direction,
                    side: *side,
                    ratio: *ratio,
                    block: stand_in(),
                    focus: false,
                },
            )?,
        };
        let half = Direction::Horizontal;
        self.move_block_sharing(session, block, &beside, half, Side::After, 0.5)?;
        self.drop_stand_in(session, &beside)
    }

    /// Gives a block a window of its own at the end of its session, if it shares one.
    ///
    /// The server only makes windows around new blocks: a stand-in opens the window.
    fn take_out(
        &self,
        session: &SessionId,
        block: &BlockId,
        origin: &Origin,
        focus: bool,
    ) -> Result<WindowId> {
        if origin.place.is_none() {
            return Ok(origin.window.clone());
        }
        let (window, beside) = self.new_window(session, &stand_in(), focus)?;
        let half = Direction::Horizontal;
        self.move_block_sharing(session, block, &beside, half, Side::After, 0.5)?;
        self.drop_stand_in(session, &beside)?;
        Ok(window)
    }

    fn drop_stand_in(&self, session: &SessionId, block: &BlockId) -> Result<()> {
        // A repair runs whole or not at all.
        let is_repair = self.chain.as_ref().is_some_and(|step| step.is_repair());
        let rex = if is_repair {
            self.clone()
        } else {
            self.anyway()
        };
        rex.close_block(session, block, Duration::ZERO).map(drop)
    }

    /// Undoes a `transfer_window`. The state may show that window no more: only the server knows.
    fn transfer_back(
        &self,
        from: &SessionId,
        window: &WindowId,
        to: &SessionId,
        before: Option<&WindowId>,
    ) -> Result<()> {
        let mut payload = json!({
            "session_id": from, "window_id": window, "to_session_id": to, "focus": true,
        });
        if let Some(before) = before {
            payload["before_window_id"] = before.as_str().into();
        }
        let mut op = self.op("session.transfer_window", payload);
        op.to_session = Some(to.clone());
        self.act_op(from, None, op)
    }

    fn put_back(&self, session: &SessionId, block: &BlockId, origin: &Origin) -> Result<()> {
        match &origin.place {
            Some(place) => self.put(session, block, place),
            None => Ok(()),
        }
    }
}

fn stand_in() -> BlockSpec {
    BlockSpec::command(&["true"])
}

/// Where a block was.
struct Origin {
    window: WindowId,
    next: Option<WindowId>,
    /// `None`: alone in its window.
    place: Option<Place>,
}

impl Origin {
    fn of(session: &Session, block: &BlockId) -> Result<Self> {
        let window = session.window_of(block).ok_or(Error::Unknown("block"))?;
        let layout = window.tiled().and_then(|layer| layer.layout.as_ref());
        Ok(Self {
            window: window.id.clone(),
            next: next_window(session, &window.id),
            place: layout.and_then(|layout| place_of(layout, block)),
        })
    }
}

fn next_window(session: &Session, id: &WindowId) -> Option<WindowId> {
    let mut windows = session.windows.iter().map(|window| &window.id);
    windows.find(|window| *window == id)?;
    windows.next().cloned()
}

fn first(node: &Node) -> &BlockId {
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
fn rebuild(node: &Node) -> Vec<(BlockId, Place)> {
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
    use crate::view::Rect;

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
