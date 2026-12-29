//! Several tabs picked at once, to close or move them together.

use rex_client::WindowId;

/// Empty most of the time: the active tab alone does not count as picked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    /// Where a range starts.
    anchor: Option<WindowId>,
    picked: Vec<WindowId>,
}

impl Selection {
    pub fn contains(&self, id: &WindowId) -> bool {
        self.picked.contains(id)
    }

    /// Gives the tabs their new ids.
    pub fn rename(&mut self, new_id: impl Fn(WindowId) -> WindowId) {
        self.anchor = self.anchor.take().map(&new_id);
        self.picked = std::mem::take(&mut self.picked)
            .into_iter()
            .map(new_id)
            .collect();
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Adds a tab, or takes it out. The first time, the active tab is picked too.
    pub fn toggle(&mut self, id: &WindowId, active: Option<&WindowId>) {
        if self.picked.is_empty() {
            self.picked.extend(active.cloned());
        }
        match self.picked.iter().position(|other| other == id) {
            Some(index) => drop(self.picked.remove(index)),
            None => self.picked.push(id.clone()),
        }
        self.anchor = Some(id.clone());
        if self.picked.len() < 2 {
            self.picked.clear();
        }
    }

    /// Picks every tab from the anchor to this one. `tabs` is the order on screen.
    pub fn extend(&mut self, id: &WindowId, active: Option<&WindowId>, tabs: &[WindowId]) {
        let anchor = self.anchor.clone().or(active.cloned());
        let place = |id: &WindowId| tabs.iter().position(|other| other == id);
        let (Some(from), Some(to)) = (anchor.as_ref().and_then(place), place(id)) else {
            return;
        };
        self.picked = tabs[from.min(to)..=from.max(to)].to_vec();
        self.anchor = anchor;
        if self.picked.len() < 2 {
            self.picked.clear();
        }
    }

    /// The tabs an action on `id` is about: all the picked ones when it is one of them. They
    /// come in the order of the screen.
    pub fn around(&self, id: &WindowId, tabs: &[WindowId]) -> Vec<WindowId> {
        if !self.contains(id) {
            return vec![id.clone()];
        }
        tabs.iter()
            .filter(|tab| self.contains(tab))
            .cloned()
            .collect()
    }

    /// Forgets the tabs that are gone.
    pub fn retain(&mut self, exists: impl Fn(&WindowId) -> bool) {
        self.picked.retain(&exists);
        self.anchor.take_if(|anchor| !exists(anchor));
        if self.picked.len() < 2 {
            self.picked.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(names: &str) -> Vec<WindowId> {
        names.split_whitespace().map(WindowId::new).collect()
    }

    #[test]
    fn the_first_pick_takes_the_active_tab_too() {
        let tabs = ids("a b c");
        let mut selection = Selection::default();
        selection.toggle(&tabs[2], Some(&tabs[0]));
        assert_eq!(selection.around(&tabs[0], &tabs), ids("a c"));
        assert_eq!(selection.around(&tabs[1], &tabs), ids("b"));
        selection.toggle(&tabs[2], Some(&tabs[0]));
        assert!(!selection.contains(&tabs[0]), "one tab is not a selection");
    }

    #[test]
    fn a_range_keeps_its_start() {
        let tabs = ids("a b c d");
        let mut selection = Selection::default();
        selection.extend(&tabs[3], Some(&tabs[1]), &tabs);
        assert_eq!(selection.around(&tabs[1], &tabs), ids("b c d"));
        selection.extend(&tabs[0], Some(&tabs[1]), &tabs);
        assert_eq!(selection.around(&tabs[0], &tabs), ids("a b"));
    }

    #[test]
    fn a_picked_tab_stays_picked_with_its_new_id() {
        let mut selection = Selection::default();
        let tabs = ids("a pending b");
        selection.toggle(&tabs[1], Some(&tabs[0]));
        selection.rename(|id| match id == tabs[1] {
            true => WindowId::new("real"),
            false => id,
        });
        let tabs = ids("a real b");
        assert_eq!(selection.around(&tabs[0], &tabs), ids("a real"));
        assert_eq!(selection.anchor.as_ref(), Some(&tabs[1]));
    }

    #[test]
    fn closed_tabs_leave_the_selection() {
        let tabs = ids("a b c");
        let mut selection = Selection::default();
        selection.extend(&tabs[2], Some(&tabs[0]), &tabs);
        selection.retain(|id| *id != tabs[1]);
        assert_eq!(selection.around(&tabs[0], &tabs), ids("a c"));
        selection.retain(|id| *id == tabs[0]);
        assert_eq!(
            selection,
            Selection {
                anchor: Some(tabs[0].clone()),
                picked: vec![]
            }
        );
    }
}
