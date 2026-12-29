//! Autobalance: the panes of a tab share it evenly, but for the dividers the user has moved.

use super::Core;
use crate::panes::even_ratios;
use crate::windows;
use dinorex_ui::{Notice, NoticeKind, Settings};
use gpui::Context;
use rex_client::{BlockId, Node, Session, SessionId, SplitId, Window, WindowId};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct Splits {
    /// What each tab of the sessions on screen had at the last look.
    seen: HashMap<WindowId, Seen>,
    /// The dividers the user has moved: they stay where they are until Balance Splits.
    kept: HashSet<SplitId>,
}

struct Seen {
    panes: HashSet<BlockId>,
    splits: HashSet<SplitId>,
}

/// The notice about a split that wanted something else than its even share.
const EVENED: &str = "evened";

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
        for (split, _) in layouts(tab).flat_map(even_ratios) {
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
        self.splits.seen.retain(|tab, _| {
            let mut sessions = state.sessions.iter();
            let session = sessions.find(|session| session.window(tab).is_some());
            session.is_some_and(|session| windows::shows_session(&self.host, &session.id, cx))
        });
        let mut changed = Vec::new();
        for tab in &session.windows {
            let now = Seen {
                panes: tab.blocks().map(|block| block.id.clone()).collect(),
                splits: split_ratios(tab).map(|(split, _)| split).collect(),
            };
            let panes = now.panes.clone();
            // Noted before the changes below, which come back here.
            let before = self.splits.seen.insert(tab.id.clone(), now);
            if let Some(before) = before
                && before.panes != panes
            {
                changed.push((tab, before));
            }
        }
        if Settings::get(cx).autobalance_splits {
            for (tab, before) in changed {
                if asked_for_ratio(tab, &before.splits, &self.splits.kept) {
                    tell_evened(cx);
                }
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

/// Two ratios this close are the same.
const CLOSE: f64 = 0.001;

/// The panes side by side in the tab, then the ones in each floating window.
fn layouts(tab: &Window) -> impl Iterator<Item = &Node> {
    tab.layers.iter().filter_map(|layer| layer.layout.as_ref())
}

fn split_ratios(tab: &Window) -> impl Iterator<Item = (SplitId, f64)> {
    let splits = layouts(tab).flat_map(even_ratios);
    splits.filter_map(|(id, _)| {
        let ratio = layouts(tab).find_map(|layout| layout.split(&id))?.ratio;
        Some((id, ratio))
    })
}

/// Whether autobalance changes a new split that was not made in two halves, such as one from
/// `rex split --ratio`.
fn asked_for_ratio(tab: &Window, before: &HashSet<SplitId>, kept: &HashSet<SplitId>) -> bool {
    const HALF: f64 = 0.5;
    let changes = ratios_to_change(tab, kept);
    split_ratios(tab).any(|(split, ratio)| {
        let is_changed = changes.iter().any(|(changed, _)| *changed == split);
        is_changed && !before.contains(&split) && (ratio - HALF).abs() > CLOSE
    })
}

fn tell_evened(cx: &mut Context<Core>) {
    let notice = Notice::new(NoticeKind::Info, "Autobalance Evened the New Split")
        .detail("Drag its divider to keep another size.")
        .about(EVENED);
    crate::shell::notify(notice, cx);
}

/// The dividers that are not at their even place, without the ones to keep.
fn ratios_to_change(tab: &Window, kept: &HashSet<SplitId>) -> Vec<(SplitId, f64)> {
    let now: HashMap<_, _> = split_ratios(tab).collect();
    let mut ratios: Vec<_> = layouts(tab).flat_map(even_ratios).collect();
    ratios.retain(|(id, ratio)| {
        let now = now.get(id);
        !kept.contains(id) && now.is_some_and(|now| (now - ratio).abs() > CLOSE)
    });
    ratios
}
