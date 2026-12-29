//! Focus and zoom.

use serde_json::json;

use crate::Result;
use crate::change::Change;
use crate::ids::*;
use crate::layout::{Toward, neighbour, opposite};
use crate::rex::Rex;
use crate::view::{Rect, Window};

impl Rex {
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

    /// Focuses the pane across that edge of `from`. At the edge of the window, `wrap` goes on from
    /// the opposite one. False when there is no such pane.
    pub fn focus_toward(
        &self,
        session: &SessionId,
        from: &BlockId,
        toward: Toward,
        wrap: bool,
    ) -> Result<bool> {
        let from = &mut from.clone();
        let view = self.session_with(session, &mut [&mut from.0])?;
        let recent = self.shared.model().recent(session);
        let next = view.window_of(from).and_then(|window| {
            let panes = visible_panes(window);
            match neighbour(&panes, from, toward, &recent) {
                None if wrap => opposite(&panes, from, toward, &recent),
                next => next,
            }
        });
        self.focus_found(session, next)
    }

    /// Focuses the pane after `from` in its window, or the one before. False at the end.
    pub fn focus_step(
        &self,
        session: &SessionId,
        from: &BlockId,
        forward: bool,
        wrap: bool,
    ) -> Result<bool> {
        let from = &mut from.clone();
        let view = self.session_with(session, &mut [&mut from.0])?;
        let window = view.window_of(from);
        let next = window.and_then(|window| window.step(from, forward, wrap));
        self.focus_found(session, next.cloned())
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
}

impl Window {
    /// The pane across that edge of `block`.
    pub fn neighbour(&self, block: &BlockId, toward: Toward) -> Option<BlockId> {
        neighbour(&visible_panes(self), block, toward, &[])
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
