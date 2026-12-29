//! When the last pane of a layout ends by itself, the floating window in front takes its place, as
//! when the user closes that pane: a tab does not stay empty under floating windows.

use super::Core;
use gpui::Context;
use rex_client::{BlockId, Session, WindowId};
use std::collections::HashMap;

#[derive(Default)]
pub struct Layouts {
    /// The panes in the layout of each tab at the last look.
    seen: HashMap<WindowId, Vec<BlockId>>,
    /// The tab that took the place of another one.
    renewed: HashMap<WindowId, WindowId>,
}

impl Core {
    pub fn fill_layouts(&mut self, session: &Session, cx: &mut Context<Self>) {
        if !session.settled {
            return;
        }
        let state = self.state.clone();
        let is_open = |tab: &WindowId| state.sessions.iter().any(|it| it.window(tab).is_some());
        self.layouts.seen.retain(|tab, _| is_open(tab));
        for tab in &session.windows {
            let layout = tab.tiled().and_then(|layer| layer.layout.as_ref());
            let panes = layout.map(|layout| layout.blocks()).unwrap_or_default();
            let panes: Vec<_> = panes.into_iter().cloned().collect();
            let is_empty = panes.is_empty() && tab.floating().next().is_some();
            let before = self.layouts.seen.insert(tab.id.clone(), panes);
            // Someone has floated or moved a pane that is still open: that is how they want it.
            let is_gone = |pane: &BlockId| state.sessions.iter().all(|it| it.block(pane).is_none());
            let has_ended =
                before.is_some_and(|panes| !panes.is_empty() && panes.iter().all(is_gone));
            if is_empty && has_ended {
                self.fill_layout(session, &tab.id, cx);
            }
        }
    }

    fn fill_layout(&mut self, session: &Session, tab: &WindowId, cx: &mut Context<Self>) {
        // Without an answer the floating windows stay as they are, and can still be docked.
        if let Ok(new) = self.try_act(cx, |rex| rex.fill_layout(&session.id, tab)) {
            if new.is_pending() {
                self.created.push(new.clone());
            }
            self.layouts.renewed.insert(tab.clone(), new);
        }
    }

    /// The tab that has the panes of this one now.
    pub fn renewed(&self, tab: WindowId) -> WindowId {
        self.layouts.renewed.get(&tab).cloned().unwrap_or(tab)
    }
}
