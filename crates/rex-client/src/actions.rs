//! What the user does. Each action shows its result in `Rex::state` at once, then asks the
//! server. If the server refuses, the change goes away and `Update::Failed` says why.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::calls::idempotency_key;
use crate::change::Change;
use crate::ids::*;
use crate::input::Input;
use crate::layout::{Anchor, Place, Toward, neighbour};
use crate::outbox::{Creates, Op};
use crate::rex::Rex;
use crate::shared::lock;
use crate::spec::{BlockSpec, NewSplit, TermSize, Theme};
use crate::view::{Content, Direction, Layer, Node, Rect, Session, Side, Window, default_label};
use crate::{Error, Result};

impl Rex {
    fn op(&self, method: &'static str, payload: Value) -> Op {
        Op::new(self.shared.next_op(), method, payload)
    }

    fn act(
        &self,
        session: &SessionId,
        change: Option<Change>,
        method: &'static str,
        payload: Value,
    ) -> Result<()> {
        self.act_op(session, change, self.op(method, payload))
    }

    fn act_op(&self, session: &SessionId, change: Option<Change>, op: Op) -> Result<()> {
        self.shared.act(session, op, |model, id| {
            if let Some(change) = change {
                model.change(session, id, change);
            }
        })
    }

    fn session(&self, id: &SessionId) -> Result<Arc<Session>> {
        let session = self.state().session(id).cloned();
        session.ok_or(Error::Unknown("session"))
    }

    /// The server's id of a block, if it has one already.
    fn known(&self, block: &BlockId) -> BlockId {
        let mut block = block.clone();
        self.shared.model().names.fix(&mut block.0);
        block
    }

    fn our_id(&self) -> Option<ClientId> {
        let state = self.state();
        Some(state.server.as_ref()?.client_id.clone())
    }

    // Focus and zoom.

    /// Focuses a block and shows its window. The other clients of the session follow.
    pub fn focus_block(&self, session: &SessionId, block: &BlockId) -> Result<()> {
        let change = Change::FocusBlock(block.clone());
        let payload = json!({"session_id": session, "block_id": block});
        self.act(session, Some(change), "session.focus_block", payload)
    }

    pub fn focus_window(&self, session: &SessionId, window: &WindowId) -> Result<()> {
        let change = Change::FocusWindow(window.clone());
        let payload = json!({"session_id": session, "window_id": window});
        self.act(session, Some(change), "session.focus_window", payload)
    }

    /// Focuses the pane across that edge of the focused one. False when there is none.
    pub fn focus_toward(&self, session: &SessionId, toward: Toward) -> Result<bool> {
        let view = self.session(session)?;
        let recent = self.shared.model().recent(session);
        let next = view.active().and_then(|window| {
            let focused = window.focused_block.as_ref()?;
            neighbour(&visible_panes(window), focused, toward, &recent)
        });
        self.focus_found(session, next)
    }

    /// Focuses the next pane of the window, or the one before. False at the end.
    pub fn focus_step(&self, session: &SessionId, forward: bool, wrap: bool) -> Result<bool> {
        let next = self.session(session)?.step(forward, wrap).cloned();
        self.focus_found(session, next)
    }

    fn focus_found(&self, session: &SessionId, block: Option<BlockId>) -> Result<bool> {
        match block {
            Some(block) => self.focus_block(session, &block).map(|()| true),
            None => Ok(false),
        }
    }

    /// Zooms a block to fill its window, or ends its zoom. The block takes focus.
    pub fn zoom(&self, session: &SessionId, block: &BlockId, on: bool) -> Result<()> {
        let change = Change::Zoom {
            block: block.clone(),
            on,
        };
        let payload = json!({"session_id": session, "block_id": block, "zoom": on});
        self.act(session, Some(change), "session.zoom_block", payload)
    }

    // New panes and windows.

    /// Creates a pane beside another one. Returns the id it has until the server answers: use it
    /// for the next actions and for `open_terminal`. `Update::Created` gives the final one.
    pub fn split(&self, session: &SessionId, split: &NewSplit) -> Result<BlockId> {
        let mut payload = json!({
            "session_id": session,
            "anchor_id": match &split.anchor {
                Anchor::Block(block) => block.as_str(),
                Anchor::Split(split) => split.as_str(),
            },
            "direction": split.direction,
            "side": split.side,
            "ratio": split.ratio,
            "layout": split.block.to_layout(),
            "focus": split.focus,
        });
        payload["idempotency_key"] = idempotency_key().into();
        let mut op = self.op("session.new_split", payload);
        let block = BlockId(pending("block", op.id));
        let split_id = SplitId(pending("split", op.id));
        op.creates = Some(Creates {
            block: block.clone(),
            split: Some(split_id.clone()),
            window: None,
        });
        let view = self.session(session)?;
        let change = Change::Split {
            place: Place {
                anchor: split.anchor.clone(),
                direction: split.direction,
                side: split.side,
                ratio: split.ratio,
            },
            split: split_id,
            block: Box::new(split.block.stand_in(block.clone(), self.our_id())),
            focus: split.focus,
            known: view.blocks().map(|block| block.id.clone()).collect(),
        };
        self.act_op(session, Some(change), op)?;
        Ok(block)
    }

    /// Creates a window at the end, with one block. Returns pending ids, as `split` does.
    pub fn new_window(
        &self,
        session: &SessionId,
        block: &BlockSpec,
        focus: bool,
    ) -> Result<(WindowId, BlockId)> {
        let mut op = self.op("session.new_window", Value::Null);
        op.payload = json!({
            "session_id": session,
            "layout": block.to_layout(),
            "focus": focus,
            "idempotency_key": idempotency_key(),
        });
        let block_id = BlockId(pending("block", op.id));
        let window_id = WindowId(pending("window", op.id));
        op.creates = Some(Creates {
            block: block_id.clone(),
            split: None,
            window: Some(window_id.clone()),
        });
        let layer = Layer {
            id: LayerId(pending("layer", op.id)),
            kind: "tiled".into(),
            bounds: Rect::FULL,
            state: None,
            layout: Some(Node::leaf(block_id.clone())),
            blocks: vec![block.stand_in(block_id.clone(), self.our_id())],
        };
        let window = Window {
            label: default_label("Window", window_id.as_str()),
            id: window_id.clone(),
            focused_block: Some(block_id.clone()),
            zoomed_block: None,
            tiled_zoomed_block: None,
            layers: vec![layer],
        };
        let view = self.session(session)?;
        let known = view.windows.iter().map(|window| window.id.clone());
        let change = Change::NewWindow {
            window: Box::new(window),
            focus,
            known: known.collect(),
        };
        self.act_op(session, Some(change), op)?;
        Ok((window_id, block_id))
    }

    // Close.

    /// Closes a block and ends its program. For `undo`, `undo_close` can bring it back: the
    /// program goes on running until then. Zero closes for good.
    pub fn close_block(&self, session: &SessionId, block: &BlockId, undo: Duration) -> Result<()> {
        let change = Change::CloseBlock(block.clone());
        let payload = json!({
            "session_id": session, "block_id": block, "undoable_for_secs": undo.as_secs(),
        });
        self.act(session, Some(change), "block.close", payload)
    }

    /// Closes a window. When it is the active one, the window used before it becomes active.
    pub fn close_window(
        &self,
        session: &SessionId,
        window: &WindowId,
        undo: Duration,
    ) -> Result<()> {
        if let Some(previous) = self.window_before(session, window)? {
            self.focus_window(session, &previous)?;
        }
        let change = Change::CloseWindow(window.clone());
        let payload = json!({
            "session_id": session, "window_id": window, "undoable_for_secs": undo.as_secs(),
        });
        self.act(session, Some(change), "session.close_window", payload)
    }

    /// The window used before the active one, if `window` is active.
    fn window_before(&self, session: &SessionId, window: &WindowId) -> Result<Option<WindowId>> {
        let view = self.session(session)?;
        if view.active_window.as_ref() != Some(window) {
            return Ok(None);
        }
        let recent = self.shared.model().recent(session);
        for block in recent.iter().rev() {
            if let Some(used) = view.window_of(block)
                && used.id != *window
            {
                return Ok(Some(used.id.clone()));
            }
        }
        Ok(None)
    }

    /// Closes a session and everything in it.
    pub fn close_session(&self, session: &SessionId, undo: Duration) -> Result<()> {
        let payload = json!({"session_id": session, "undoable_for_secs": undo.as_secs()});
        let op = self.op("session.destroy", payload);
        self.shared
            .act(session, op, |model, id| model.close_session(session, id))
    }

    // Layout.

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
        let op = self.op("session.move_block", payload);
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
        let op = self.op("session.move", payload);
        self.shared.act(session, op, |model, _| {
            model.move_session(session, before);
        })
    }

    // Labels. An empty one brings back the default.

    pub fn label_session(&self, session: &SessionId, label: &str) -> Result<()> {
        // Only the server knows the default.
        let change = (!label.is_empty()).then(|| Change::SessionLabel(label.to_owned()));
        let payload = json!({"session_id": session, "label": label});
        self.act(session, change, "session.set_label", payload)
    }

    pub fn label_window(&self, session: &SessionId, window: &WindowId, label: &str) -> Result<()> {
        let change = Change::WindowLabel {
            window: window.clone(),
            label: label.to_owned(),
        };
        let payload = json!({"session_id": session, "window_id": window, "label": label});
        self.act(session, Some(change), "session.set_window_label", payload)
    }

    pub fn label_block(&self, session: &SessionId, block: &BlockId, label: &str) -> Result<()> {
        let change = Change::BlockLabel {
            block: block.clone(),
            label: label.to_owned(),
        };
        let payload = json!({"session_id": session, "block_id": block, "label": label});
        self.act(session, Some(change), "session.set_block_label", payload)
    }

    // Size, theme and input of a terminal.

    /// Makes these blocks follow our size and theme.
    pub fn own_blocks(&self, session: &SessionId, blocks: &[BlockId]) -> Result<()> {
        let payload = json!({"session_id": session, "block_ids": blocks, "mode": "take"});
        self.act(session, None, "session.own_block", payload)
    }

    /// Gives these blocks back to the client that had them before.
    pub fn disown_blocks(&self, session: &SessionId, blocks: &[BlockId]) -> Result<()> {
        let payload = json!({"session_id": session, "block_ids": blocks});
        self.act(session, None, "session.disown_block", payload)
    }

    /// Asks for a size. It counts while we own the block, and the server keeps it for later.
    /// Resize the drawn terminal only when its stream says so.
    pub fn resize_terminal(
        &self,
        session: &SessionId,
        block: &BlockId,
        size: TermSize,
    ) -> Result<()> {
        self.shared.link()?;
        let block = self.known(block);
        let mut wishes = lock(&self.shared.wishes);
        let wish = wishes.entry(block.clone()).or_default();
        if wish.size == Some(size) {
            return Ok(());
        }
        wish.size = Some(size);
        drop(wishes);
        self.shared.send_size(session, &block, size);
        Ok(())
    }

    /// Asks for default colors, with the same rules as the size.
    pub fn set_theme(&self, session: &SessionId, block: &BlockId, theme: &Theme) -> Result<()> {
        self.shared.link()?;
        let block = self.known(block);
        let mut wishes = lock(&self.shared.wishes);
        wishes.entry(block.clone()).or_default().theme = Some(theme.clone());
        drop(wishes);
        self.shared.send_theme(session, &block, theme);
        Ok(())
    }

    /// Sends what the user typed or did with the mouse. Inputs reach the program in the order of
    /// the calls, also between the pane actions above.
    pub fn input(&self, session: &SessionId, block: &BlockId, input: &Input) -> Result<()> {
        let payload = json!({
            "session_id": session, "block_id": block, "event": input.to_event(),
        });
        self.act(session, None, "block.event", payload)
    }
}

/// The panes of a window as they are on screen.
fn visible_panes(window: &Window) -> Vec<(BlockId, Rect)> {
    let mut panes = Vec::new();
    for layer in &window.layers {
        let Some(layout) = &layer.layout else {
            continue;
        };
        if layer.is_minimized() {
            continue;
        }
        for block in layout.blocks() {
            if let Some(rect) = layout.rect_of(block) {
                panes.push((block.clone(), rect));
            }
        }
    }
    panes
}

fn first_block(node: &Node) -> &BlockId {
    match &node.content {
        Content::Block(block) => block,
        Content::Split(split) => first_block(&split.before),
    }
}
