//! Which panes had the focus last, in each tab.

use rex_client::{BlockId, State, WindowId};
use std::collections::HashMap;

#[derive(Default)]
pub struct Recent {
    /// For each tab, its panes from the last used one to the first.
    tabs: HashMap<WindowId, Vec<BlockId>>,
    /// The panes where the user was, in every window, in the same order.
    visits: Vec<BlockId>,
}

fn put_first(panes: &mut Vec<BlockId>, pane: &BlockId) {
    if panes.first() != Some(pane) {
        panes.retain(|other| other != pane);
        panes.insert(0, pane.clone());
    }
}

impl Recent {
    pub fn update(&mut self, state: &State) {
        self.tabs.retain(|tab, _| {
            let mut sessions = state.sessions.iter();
            sessions.any(|session| session.window(tab).is_some())
        });
        self.visits.retain(|pane| state.session_of(pane).is_some());
        for tab in state.sessions.iter().flat_map(|session| &session.windows) {
            if let Some(focused) = &tab.focused_block {
                self.focus(&tab.id, focused);
            }
        }
    }

    fn focus(&mut self, tab: &WindowId, pane: &BlockId) {
        put_first(self.tabs.entry(tab.clone()).or_default(), pane);
    }

    /// The user is in this pane.
    pub fn visit(&mut self, pane: &BlockId) {
        put_first(&mut self.visits, pane);
    }

    /// To sort by: the pane where the user is now has 0.
    pub fn last_use(&self, pane: &BlockId) -> usize {
        let place = self.visits.iter().position(|other| other == pane);
        place.unwrap_or(usize::MAX)
    }

    /// To sort by: the last used pane has 0, and the ones never used come at the end.
    pub fn rank(&self, tab: &WindowId, pane: &BlockId) -> usize {
        let panes = self.tabs.get(tab);
        let place = panes.and_then(|panes| panes.iter().position(|other| other == pane));
        place.unwrap_or(usize::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_focused_pane_comes_first() {
        let tab = WindowId::new("tab");
        let mut recent = Recent::default();
        for pane in ["a", "b", "c", "a"] {
            recent.focus(&tab, &BlockId::new(pane));
        }
        let mut panes = ["never", "b", "c", "a"];
        panes.sort_by_key(|pane| recent.rank(&tab, &BlockId::new(pane)));
        assert_eq!(panes, ["a", "c", "b", "never"]);
    }

    #[test]
    fn the_last_visited_pane_comes_first() {
        let mut recent = Recent::default();
        for pane in ["a", "b", "a"] {
            recent.visit(&BlockId::new(pane));
        }
        let rank = |pane| recent.last_use(&BlockId::new(pane));
        assert_eq!((rank("a"), rank("b"), rank("c")), (0, 1, usize::MAX));
    }
}
