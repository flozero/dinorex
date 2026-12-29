//! Autobalance: the panes of a tab share it evenly, but for the dividers the user has moved.

use super::Core;
use crate::panes::even_ratios;
use crate::windows;
use dinorex_ui::Settings;
use gpui::Context;
use rex_client::{BlockId, Session, SessionId, SplitId, Window, WindowId};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct Splits {
    /// The panes of each tab of the sessions on screen, as they were at the last look.
    panes: HashMap<WindowId, HashSet<BlockId>>,
    /// The dividers the user has moved: they stay where they are until Balance Splits.
    kept: HashSet<SplitId>,
}

impl Core {
    /// Puts a divider where the user wants it. Autobalance leaves it there.
    pub fn set_ratio(
        &mut self,
        session: &SessionId,
        split: &SplitId,
        ratio: f64,
        cx: &mut Context<Self>,
    ) {
        self.splits.kept.insert(split.clone());
        // The screen already shows a refusal.
        let _ = self.try_act(cx, |rex| rex.resize_split(session, split, ratio));
    }

    /// Gives every pane of the tab its even share, the moved dividers included.
    pub fn balance(&mut self, session: &SessionId, tab: &Window, cx: &mut Context<Self>) {
        for (split, _) in tiles(tab).map(even_ratios).unwrap_or_default() {
            self.splits.kept.remove(&split);
        }
        self.even(session, tab, cx);
    }

    /// Evens one split, and leaves its divider to autobalance again.
    pub fn even_split(
        &mut self,
        session: &SessionId,
        tab: &Window,
        split: &SplitId,
        cx: &mut Context<Self>,
    ) {
        self.splits.kept.remove(split);
        let changes = ratios_to_change(tab, &HashSet::new());
        if let Some((_, ratio)) = changes.iter().find(|(id, _)| id == split) {
            let _ = self.try_act(cx, |rex| rex.resize_split(session, split, *ratio));
        }
    }

    /// Evens the tabs of a session on screen where a pane has opened or closed since the last
    /// look.
    pub fn balance_new_panes(&mut self, session: &Session, cx: &mut Context<Self>) {
        let state = self.state.clone();
        self.splits.panes.retain(|tab, _| {
            let mut sessions = state.sessions.iter();
            let session = sessions.find(|session| session.window(tab).is_some());
            session.is_some_and(|session| windows::shows_session(&session.id, cx))
        });
        let mut changed = Vec::new();
        for tab in &session.windows {
            let panes: HashSet<_> = tab.blocks().map(|block| block.id.clone()).collect();
            // Noted before the changes below, which come back here.
            let before = self.splits.panes.insert(tab.id.clone(), panes.clone());
            if before.is_some_and(|before| before != panes) {
                changed.push(tab);
            }
        }
        if Settings::get(cx).autobalance_splits {
            for tab in changed {
                self.even(&session.id, tab, cx);
            }
        }
    }

    fn even(&mut self, session: &SessionId, tab: &Window, cx: &mut Context<Self>) {
        for (split, ratio) in ratios_to_change(tab, &self.splits.kept) {
            let _ = self.try_act(cx, |rex| rex.resize_split(session, &split, ratio));
        }
    }
}

fn tiles(tab: &Window) -> Option<&rex_client::Node> {
    tab.tiled()?.layout.as_ref()
}

/// The dividers that are not at their even place, without the ones to keep.
fn ratios_to_change(tab: &Window, kept: &HashSet<SplitId>) -> Vec<(SplitId, f64)> {
    const CLOSE: f64 = 0.001;
    let Some(layout) = tiles(tab) else {
        return Vec::new();
    };
    let mut ratios = even_ratios(layout);
    ratios.retain(|(id, ratio)| {
        let now = layout.split(id).map(|split| split.ratio);
        !kept.contains(id) && now.is_some_and(|now| (now - ratio).abs() > CLOSE)
    });
    ratios
}
