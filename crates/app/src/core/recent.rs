//! Which panes had the focus last, in each tab.

use rex_client::{BlockId, State, WindowId};
use std::collections::HashMap;

/// For each tab, its panes from the last used one to the first.
#[derive(Default)]
pub struct Recent(HashMap<WindowId, Vec<BlockId>>);

impl Recent {
    pub fn update(&mut self, state: &State) {
        self.0.retain(|tab, _| {
            let mut sessions = state.sessions.iter();
            sessions.any(|session| session.window(tab).is_some())
        });
        for tab in state.sessions.iter().flat_map(|session| &session.windows) {
            if let Some(focused) = &tab.focused_block {
                self.focus(&tab.id, focused);
            }
        }
    }

    fn focus(&mut self, tab: &WindowId, pane: &BlockId) {
        let panes = self.0.entry(tab.clone()).or_default();
        if panes.first() != Some(pane) {
            panes.retain(|other| other != pane);
            panes.insert(0, pane.clone());
        }
    }

    /// To sort by: the last used pane has 0, and the ones never used come at the end.
    pub fn rank(&self, tab: &WindowId, pane: &BlockId) -> usize {
        let panes = self.0.get(tab);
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
        panes.sort_by_key(|pane| recent.rank(&tab, &BlockId::new(*pane)));
        assert_eq!(panes, ["a", "c", "b", "never"]);
    }
}
