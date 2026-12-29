//! Floating layers: panes over the layout of a window.

use serde_json::{Value, json};

use crate::Error;
use crate::Result;
use crate::calls::idempotency_key;
use crate::change::Change;
use crate::ids::*;
use crate::layers::MINIMIZED;
use crate::outbox::Creates;
use crate::rex::Rex;
use crate::spec::BlockSpec;
use crate::view::{Layer, Rect};

impl Rex {
    /// Takes a pane out of the layout and puts it in front, at `bounds` of its window. To put it
    /// back, move it beside a pane of the layout. Returns the id of its layer, pending until the
    /// server answers.
    pub fn float_block(
        &self,
        session: &SessionId,
        block: &BlockId,
        bounds: Rect,
    ) -> Result<LayerId> {
        let bounds = bounds.fitted();
        let payload = json!({"session_id": session, "block_id": block, "bounds": bounds});
        let mut op = self.op("session.float_block", payload);
        let layer = LayerId(pending("layer", op.id));
        op.layers = Some(layer.clone());
        let change = Change::Float {
            block: block.clone(),
            layer: layer.clone(),
            bounds,
        };
        self.act_op(session, Some(change), op)?;
        Ok(layer)
    }

    /// Creates a pane that floats in front, at `bounds` of a window. Returns pending ids, as
    /// `split` does.
    pub fn new_floating(
        &self,
        session: &SessionId,
        window: &WindowId,
        block: &BlockSpec,
        bounds: Rect,
        focus: bool,
    ) -> Result<(LayerId, BlockId)> {
        let bounds = bounds.fitted();
        let mut op = self.op("session.new_layer", Value::Null);
        op.payload = json!({
            "session_id": session,
            "window_id": window,
            "bounds": bounds,
            "layout": block.to_layout(),
            "focus": focus,
            "idempotency_key": idempotency_key(),
        });
        let block_id = BlockId(pending("block", op.id));
        let layer_id = LayerId(pending("layer", op.id));
        op.creates = Some(Creates {
            block: block_id.clone(),
            split: None,
            window: None,
        });
        op.layers = Some(layer_id.clone());
        let view = self.session(session)?;
        let window = view.window(window).ok_or(Error::Unknown("window"))?;
        let stand_in = block.stand_in(block_id.clone(), self.our_id());
        let change = Change::NewLayer {
            window: window.id.clone(),
            layer: Box::new(Layer::floating(layer_id.clone(), stand_in, bounds)),
            focus,
            known: window.layers.iter().map(|layer| layer.id.clone()).collect(),
        };
        self.act_op(session, Some(change), op)?;
        Ok((layer_id, block_id))
    }

    /// Moves or resizes a floating layer. Call it for each move of a drag: only the newest place
    /// is sent once the server has answered the one before.
    pub fn resize_layer(&self, session: &SessionId, layer: &LayerId, bounds: Rect) -> Result<()> {
        self.shared.link()?;
        let bounds = bounds.fitted();
        let payload = json!({"session_id": session, "layer_id": layer, "bounds": bounds});
        let change = Change::Bounds {
            layer: layer.clone(),
            bounds,
        };
        let op = self.op("session.resize_layer", payload);
        self.act_latest(session, change, format!("bounds {layer}"), op);
        Ok(())
    }

    /// Puts a floating layer in front of the others. Focus stays where it is.
    pub fn raise_layer(&self, session: &SessionId, layer: &LayerId) -> Result<()> {
        let payload = json!({"session_id": session, "layer_id": layer});
        let change = Change::Raise(layer.clone());
        self.act(session, Some(change), "session.raise_layer", payload)
    }

    /// Hides a floating layer, whose programs go on. The server refuses to hide the last panes of
    /// a window.
    pub fn minimize_layer(&self, session: &SessionId, layer: &LayerId) -> Result<()> {
        let payload = json!({"session_id": session, "layer_id": layer, "state": MINIMIZED});
        let change = Change::Minimize(layer.clone());
        self.act(session, Some(change), "session.set_layer_state", payload)
    }

    /// Shows a minimized layer again, in front and with focus.
    pub fn restore_layer(&self, session: &SessionId, layer: &LayerId) -> Result<()> {
        let payload = json!({
            "session_id": session, "layer_id": layer, "state": "normal", "focus": true,
        });
        let change = Change::Restore(layer.clone());
        self.act(session, Some(change), "session.set_layer_state", payload)
    }
}
