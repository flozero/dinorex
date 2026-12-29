//! Names of sessions, windows and panes. An empty one brings back the default.

use serde_json::json;

use crate::Result;
use crate::change::Change;
use crate::ids::*;
use crate::rex::Rex;

impl Rex {
    pub fn label_session(&self, session: &SessionId, label: &str) -> Result<()> {
        // Only the server knows the default.
        let change = (!label.is_empty()).then(|| Change::SessionLabel(label.to_owned()));
        let payload = json!({"session_id": session, "label": label});
        self.act_held(session, change, "session.set_label", payload)
    }

    pub fn label_window(&self, session: &SessionId, window: &WindowId, label: &str) -> Result<()> {
        let change = Change::WindowLabel {
            window: window.clone(),
            label: label.to_owned(),
        };
        let payload = json!({"session_id": session, "window_id": window, "label": label});
        self.act_held(session, Some(change), "session.set_window_label", payload)
    }

    pub fn label_block(&self, session: &SessionId, block: &BlockId, label: &str) -> Result<()> {
        let change = Change::BlockLabel {
            block: block.clone(),
            label: label.to_owned(),
        };
        let payload = json!({"session_id": session, "block_id": block, "label": label});
        self.act_held(session, Some(change), "session.set_block_label", payload)
    }
}
