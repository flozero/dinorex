//! Moving and resizing panes, windows and sessions.

use serde_json::json;

use crate::change::Change;
use crate::ids::*;
use crate::layout::{Anchor, Place};
use crate::rex::Rex;
use crate::view::{Content, Direction, Node, Side, Window};
use crate::{Error, Result};

impl Rex {
    /// Moves the divider of a split. Call it for each move of a drag: only the newest ratio is
    /// sent once the server has answered the one before.
    pub fn resize_split(&self, session: &SessionId, split: &SplitId, ratio: f64) -> Result<()> {
        self.shared.link()?;
        let split = &mut split.clone();
        let view = self.session_with(session, &mut [&mut split.0])?;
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
        self.move_block_sharing(session, block, beside, direction, side, 0.5)
    }

    /// The same, with the share of the left or top part.
    pub(super) fn move_block_sharing(
        &self,
        session: &SessionId,
        block: &BlockId,
        beside: &BlockId,
        direction: Direction,
        side: Side,
        ratio: f64,
    ) -> Result<()> {
        let payload = json!({
            "session_id": session,
            "block_id": block,
            "anchor_block_id": beside,
            "direction": direction,
            "side": side,
            "ratio": ratio,
        });
        let mut op = self.op("session.move_block", payload);
        // The server does not keep the moves in order with everything else.
        op.hold = true;
        let split = SplitId(pending("split", op.id));
        op.splits = Some(split.clone());
        let change = Change::MoveBlock {
            block: block.clone(),
            place: Place {
                anchor: Anchor::Block(beside.clone()),
                direction,
                side,
                ratio,
            },
            split,
        };
        self.act_op(session, Some(change), op)
    }

    pub fn swap_blocks(&self, session: &SessionId, one: &BlockId, two: &BlockId) -> Result<()> {
        let (mut one, mut two) = (one.clone(), two.clone());
        let view = self.session_with(session, &mut [&mut one.0, &mut two.0])?;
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
    /// end: open them again in the other session. That can be done at once.
    pub fn transfer_window(
        &self,
        from: &SessionId,
        window: &WindowId,
        to: &SessionId,
        before: Option<&WindowId>,
        focus: bool,
    ) -> Result<()> {
        let window = &mut window.clone();
        let view = self.session_with(from, &mut [&mut window.0])?;
        let moved = view.window(window).ok_or(Error::Unknown("window"))?;
        self.move_to_session(from, moved.clone(), to, before, focus)
    }

    /// The same for a window that the session does not show yet, or no more.
    pub(super) fn move_to_session(
        &self,
        from: &SessionId,
        moved: Window,
        to: &SessionId,
        before: Option<&WindowId>,
        focus: bool,
    ) -> Result<()> {
        let window = moved.id.clone();
        let mut payload = json!({
            "session_id": from, "window_id": window, "to_session_id": to, "focus": focus,
        });
        if let Some(before) = before {
            payload["before_window_id"] = before.as_str().into();
        }
        let mut op = self.op("session.transfer_window", payload);
        op.to_session = Some(to.clone());
        // The terminals are opened in the other session next: they must be there.
        op.hold = true;
        let added = Change::AddWindow {
            window: Box::new(moved),
            before: before.cloned(),
            focus,
        };
        let removed = Change::CloseWindow(window);
        let shows = op.shows();
        self.shared.act(from, op, |model, id| {
            if !shows {
                return;
            }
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
