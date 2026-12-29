//! Closing panes, windows and sessions. Each function gives a number, that `Update::Failed` has
//! if the server refuses: `undo_close` then has one thing less to bring back.

use std::time::Duration;

use serde_json::{Value, json};

use crate::Result;
use crate::change::Change;
use crate::ids::*;
use crate::rex::Rex;

impl Rex {
    /// Closes a block and ends its program. For `undo`, `undo_close` can bring it back: the
    /// program goes on running until then. Zero closes for good.
    pub fn close_block(&self, session: &SessionId, block: &BlockId, undo: Duration) -> Result<u64> {
        let change = Change::CloseBlock(block.clone());
        let payload = json!({
            "session_id": session, "block_id": block, "undoable_for_secs": undo.as_secs(),
        });
        self.close_one(session, change, "block.close", payload)
    }

    /// Closes a window. When it is the active one, the window used before it becomes active.
    pub fn close_window(
        &self,
        session: &SessionId,
        window: &WindowId,
        undo: Duration,
    ) -> Result<u64> {
        if let Some(previous) = self.window_before(session, window)? {
            self.focus_window(session, &previous)?;
        }
        let change = Change::CloseWindow(window.clone());
        let payload = json!({
            "session_id": session, "window_id": window, "undoable_for_secs": undo.as_secs(),
        });
        self.close_one(session, change, "session.close_window", payload)
    }

    fn close_one(
        &self,
        session: &SessionId,
        change: Change,
        method: &'static str,
        payload: Value,
    ) -> Result<u64> {
        let op = self.op(method, payload);
        let id = op.id;
        self.act_op(session, Some(change), op)?;
        Ok(id)
    }

    /// The window used before the active one, if `window` is active.
    fn window_before(&self, session: &SessionId, window: &WindowId) -> Result<Option<WindowId>> {
        let window = &mut window.clone();
        let view = self.session_with(session, &mut [&mut window.0])?;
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
    pub fn close_session(&self, session: &SessionId, undo: Duration) -> Result<u64> {
        let payload = json!({"session_id": session, "undoable_for_secs": undo.as_secs()});
        let mut op = self.op("session.destroy", payload);
        // The server hides it at once then. Without undo, it waits for the programs to end.
        op.hold = !undo.is_zero();
        let id = op.id;
        self.shared
            .act(session, op, |model, id| model.close_session(session, id))?;
        Ok(id)
    }
}
