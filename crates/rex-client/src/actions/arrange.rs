//! Moving and resizing panes, windows and sessions.

use std::time::Duration;

use serde_json::json;

use crate::change::Change;
use crate::ids::*;
use crate::layout::{Anchor, Place};
use crate::rex::Rex;
use crate::spec::BlockSpec;
use crate::view::{Content, Direction, Node, Side};
use crate::{Error, Result};

impl Rex {
    /// Moves the divider of a split. Call it for each move of a drag: only the newest ratio is
    /// sent once the server has answered the one before.
    pub fn resize_split(&self, session: &SessionId, split: &SplitId, ratio: f64) -> Result<()> {
        self.shared.link()?;
        let view = self.session(session)?;
        let found = view.split(split).ok_or(Error::Unknown("split"))?;
        // The server finds the split between two blocks: any two from its two parts.
        let (before, after) = (first_block(&found.before), first_block(&found.after));
        let payload = json!({
            "session_id": session,
            "direction": found.direction,
            "before_block_id": before,
            "after_block_id": after,
            "ratio": ratio,
        });
        let mut op = self.op("session.resize_pane", payload);
        op.session = Some(session.clone());
        let change = Change::Ratio {
            split: split.clone(),
            ratio,
        };
        self.shared
            .edit(|model| model.change(session, op.id, change));
        self.shared
            .latest
            .send(&self.shared, format!("ratio {split}"), op);
        Ok(())
    }

    /// Moves a block beside another one, which can be in another window of the session.
    pub fn move_block(
        &self,
        session: &SessionId,
        block: &BlockId,
        beside: &BlockId,
        direction: Direction,
        side: Side,
    ) -> Result<()> {
        const RATIO: f64 = 0.5;
        let payload = json!({
            "session_id": session,
            "block_id": block,
            "anchor_block_id": beside,
            "direction": direction,
            "side": side,
            "ratio": RATIO,
        });
        let mut op = self.op("session.move_block", payload);
        // The server closes and moves whole windows out of this order.
        op.hold = true;
        let change = Change::MoveBlock {
            block: block.clone(),
            place: Place {
                anchor: Anchor::Block(beside.clone()),
                direction,
                side,
                ratio: RATIO,
            },
            split: SplitId(pending("split", op.id)),
        };
        self.act_op(session, Some(change), op)
    }

    /// Moves a block to a new window of its session, just before another window or to the end.
    /// Its program goes on running. Returns the pending id of the window.
    ///
    /// The server only makes windows around new blocks: a stand-in opens the window, and closes
    /// for good once the block is there.
    pub fn move_block_to_new_window(
        &self,
        session: &SessionId,
        block: &BlockId,
        before: Option<&WindowId>,
        focus: bool,
    ) -> Result<WindowId> {
        let view = self.session(session)?;
        view.block(&self.known(block))
            .ok_or(Error::Unknown("block"))?;
        let nothing = BlockSpec::command(&["true"]);
        let (window, stand_in) = self.new_window(session, &nothing, focus)?;
        self.move_block(
            session,
            block,
            &stand_in,
            Direction::Horizontal,
            Side::After,
        )?;
        self.close_block(session, &stand_in, Duration::ZERO)?;
        if before.is_some() {
            self.move_window(session, &window, before)?;
        }
        Ok(window)
    }

    pub fn swap_blocks(&self, session: &SessionId, one: &BlockId, two: &BlockId) -> Result<()> {
        let view = self.session(session)?;
        let (one, two) = (self.known(one), self.known(two));
        let mut blocks = view.blocks().map(|block| &block.id);
        let first = blocks.find(|id| **id == one || **id == two);
        let (first, second) = match first.ok_or(Error::Unknown("block"))? {
            id if *id == one => (one, two),
            _ => (two, one),
        };
        let payload = json!({
            "session_id": session, "block_id": first, "other_block_id": second,
        });
        let change = Change::Swap { first, second };
        self.act(session, Some(change), "session.swap_blocks", payload)
    }

    /// Moves a window just before another one, or to the end.
    pub fn move_window(
        &self,
        session: &SessionId,
        window: &WindowId,
        before: Option<&WindowId>,
    ) -> Result<()> {
        let change = Change::MoveWindow {
            window: window.clone(),
            before: before.cloned(),
        };
        let mut payload = json!({"session_id": session, "window_id": window});
        if let Some(before) = before {
            payload["before_window_id"] = before.as_str().into();
        }
        self.act(session, Some(change), "session.move_window", payload)
    }

    /// Moves a window to another session. Its programs go on running, but its terminal streams
    /// end: open them again in the other session.
    pub fn transfer_window(
        &self,
        from: &SessionId,
        window: &WindowId,
        to: &SessionId,
        before: Option<&WindowId>,
        focus: bool,
    ) -> Result<()> {
        let view = self.session(from)?;
        let moved = view.window(window).ok_or(Error::Unknown("window"))?.clone();
        let mut payload = json!({
            "session_id": from, "window_id": window, "to_session_id": to, "focus": focus,
        });
        if let Some(before) = before {
            payload["before_window_id"] = before.as_str().into();
        }
        let mut op = self.op("session.transfer_window", payload);
        op.to_session = Some(to.clone());
        let added = Change::AddWindow {
            window: Box::new(moved),
            before: before.cloned(),
            focus,
        };
        let removed = Change::CloseWindow(window.clone());
        self.shared.act(from, op, |model, id| {
            model.change(from, id, removed);
            model.change(to, id, added);
        })
    }

    /// Moves a session just before another one, or to the end.
    pub fn move_session(&self, session: &SessionId, before: Option<&SessionId>) -> Result<()> {
        let mut payload = json!({ "session_id": session });
        if let Some(before) = before {
            payload["before_session_id"] = before.as_str().into();
        }
        let mut op = self.op("session.move", payload);
        op.hold = true;
        self.shared.act(session, op, |model, id| {
            model.show_move(id, session, before);
        })
    }
}

fn first_block(node: &Node) -> &BlockId {
    match &node.content {
        Content::Block(block) => block,
        Content::Split(split) => first_block(&split.before),
    }
}
