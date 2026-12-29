//! New panes and windows.

use serde_json::{Value, json};

use crate::Result;
use crate::calls::idempotency_key;
use crate::change::Change;
use crate::ids::*;
use crate::layout::{Anchor, Place};
use crate::outbox::Creates;
use crate::rex::Rex;
use crate::spec::{BlockSpec, NewSplit};
use crate::view::{Block, Layer, Node, Rect, Window, default_label};

impl Rex {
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
        let pane = block.stand_in(block_id.clone(), self.our_id());
        let window = self.window_of_one(window_id.clone(), pane);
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

    /// A new window as the server will make it around this pane.
    pub(super) fn window_of_one(&self, id: WindowId, pane: Block) -> Window {
        let layer = Layer {
            id: LayerId(pending("layer", self.shared.next_op())),
            kind: "tiled".into(),
            bounds: Rect::FULL,
            state: None,
            layout: Some(Node::leaf(pane.id.clone())),
            blocks: vec![pane.clone()],
        };
        Window {
            label: default_label("Window", id.as_str()),
            id,
            focused_block: Some(pane.id),
            zoomed_block: None,
            tiled_zoomed_block: None,
            layers: vec![layer],
        }
    }

    /// What became of the pane with this id. The state can show a new pane before the answer that
    /// says which one it is. `Update::Changed` comes after each answer.
    pub fn made_block(&self, block: &BlockId) -> Made<BlockId> {
        self.shared.made(block, block.as_str(), BlockId::new)
    }

    /// The same for a window.
    pub fn made_window(&self, window: &WindowId) -> Made<WindowId> {
        self.shared.made(window, window.as_str(), WindowId::new)
    }
}
