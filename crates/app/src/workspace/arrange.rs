//! Closing, moving and stepping through tabs and sessions.

use super::{Named, Workspace};
use dinorex_ui::Settings;
use gpui::{App, Context};
use rex_client::{SessionId, WindowId};

impl Workspace {
    /// The tab an action is about: the one of the open menu, else the one on screen.
    pub fn current_tab(&self, cx: &App) -> Option<(SessionId, WindowId)> {
        match &self.target {
            Some(Named::Tab(session, tab)) => Some((session.clone(), tab.clone())),
            Some(Named::Session(_)) => None,
            None => {
                let session = self.session(cx)?;
                Some((session.id.clone(), session.active_window.clone()?))
            }
        }
    }

    pub fn current_session(&self) -> Option<SessionId> {
        match &self.target {
            Some(Named::Tab(session, _) | Named::Session(session)) => Some(session.clone()),
            None => self.session.clone(),
        }
    }

    /// The current tab with the ones picked with it.
    fn current_tabs(&self, cx: &App) -> Option<(SessionId, Vec<WindowId>)> {
        let (session, tab) = self.current_tab(cx)?;
        let tabs = self.tabs_of(&session, cx);
        let around = self.selection.around(&tab, &tabs);
        Some((session, around))
    }

    fn tabs_of(&self, session: &SessionId, cx: &App) -> Vec<WindowId> {
        let session = self.find(session, cx);
        let windows = session.iter().flat_map(|session| &session.windows);
        windows.map(|window| window.id.clone()).collect()
    }

    /// Every tab in the order of the screen. A sidebar shows the tabs of all the sessions.
    fn tabs_on_screen(&self, cx: &App) -> Vec<(SessionId, WindowId)> {
        let sidebar = Settings::get(cx).toolbar_placement.is_sidebar();
        let state = self.core.read(cx).state();
        let shown = |id: &SessionId| {
            Some(id) == self.session.as_ref() || (sidebar && !self.is_collapsed(id))
        };
        let sessions = state.sessions.iter().filter(|session| shown(&session.id));
        let tabs = sessions.flat_map(|session| {
            let tab = |window: &rex_client::Window| (session.id.clone(), window.id.clone());
            session.windows.iter().map(tab)
        });
        tabs.collect()
    }

    /// Goes to the next tab, or to the one before. After the last one comes the first.
    pub fn step_tab(&mut self, forward: bool, cx: &mut Context<Self>) {
        let tabs = self.tabs_on_screen(cx);
        let current = self.session(cx).and_then(|session| {
            let active = session.active_window.clone()?;
            Some((session.id.clone(), active))
        });
        let place = tabs.iter().position(|tab| Some(tab) == current.as_ref());
        if let Some(place) = place {
            let (session, tab) = &tabs[step(place, tabs.len(), forward)];
            self.go_to(session, tab, cx);
        }
    }

    /// Goes to a tab by its place on screen. The ninth is the last one, however many there are.
    pub fn go_to_place(&mut self, number: usize, cx: &mut Context<Self>) {
        let tabs = self.tabs_on_screen(cx);
        let found = match number {
            9 => tabs.last(),
            _ => tabs.get(number.wrapping_sub(1)),
        };
        if let Some((session, tab)) = found {
            self.go_to(session, tab, cx);
        }
    }

    pub fn step_session(&mut self, forward: bool, cx: &mut Context<Self>) {
        let sessions = self.core.read(cx).state().sessions.clone();
        let current = self.session.as_ref();
        let place = sessions.iter().position(|other| Some(&other.id) == current);
        if let Some(place) = place {
            let next = step(place, sessions.len(), forward);
            self.show_session(&sessions[next].id, cx);
        }
    }

    pub fn close_tabs(&mut self, session: &SessionId, tabs: &[WindowId], cx: &mut Context<Self>) {
        let undo = Settings::get(cx).undo_close_limit;
        let active = self
            .find(session, cx)
            .and_then(|found| found.active_window.clone());
        // The one on screen goes last, so that the tab used before it is not one of these.
        let (last, first): (Vec<_>, Vec<_>) =
            tabs.iter().partition(|tab| Some(*tab) == active.as_ref());
        self.core.update(cx, |core, cx| {
            for tab in first.into_iter().chain(last) {
                core.act(cx, |rex| rex.close_window(session, tab, undo));
            }
        });
    }

    pub fn close_current_tabs(&mut self, cx: &mut Context<Self>) {
        if let Some((session, tabs)) = self.current_tabs(cx) {
            self.close_tabs(&session, &tabs, cx);
        }
    }

    pub fn close_other_tabs(&mut self, cx: &mut Context<Self>) {
        if let Some((session, kept)) = self.current_tabs(cx) {
            let mut others = self.tabs_of(&session, cx);
            others.retain(|tab| !kept.contains(tab));
            self.close_tabs(&session, &others, cx);
        }
    }

    /// Closes the focused pane, and the tab with its last pane.
    pub fn close_pane(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session(cx) else {
            return;
        };
        let Some(tab) = session.active() else { return };
        let undo = Settings::get(cx).undo_close_limit;
        match &tab.focused_block {
            Some(block) if tab.blocks().count() > 1 => {
                self.core.update(cx, |core, cx| {
                    core.act(cx, |rex| rex.close_block(&session.id, block, undo))
                });
            }
            _ => self.close_tabs(&session.id, std::slice::from_ref(&tab.id), cx),
        }
    }

    pub fn close_session(&mut self, session: &SessionId, cx: &mut Context<Self>) {
        let undo = Settings::get(cx).undo_close_limit;
        self.core.update(cx, |core, cx| {
            core.act(cx, |rex| rex.close_session(session, undo))
        });
    }

    /// Moves a tab one place left or right.
    pub fn shift_tab(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some((session, tab)) = self.current_tab(cx) else {
            return;
        };
        let tabs = self.tabs_of(&session, cx);
        let Some(place) = tabs.iter().position(|other| *other == tab) else {
            return;
        };
        if let Some(to) = shifted(place, tabs.len(), forward) {
            self.move_tab(&session, &tab, to, cx);
        }
    }

    /// Puts a tab at that place among the others.
    pub fn move_tab(
        &mut self,
        session: &SessionId,
        tab: &WindowId,
        to: usize,
        cx: &mut Context<Self>,
    ) {
        let before = before(&self.tabs_of(session, cx), tab, to);
        self.core.update(cx, |core, cx| {
            core.act(cx, |rex| rex.move_window(session, tab, before.as_ref()))
        });
    }

    pub fn shift_session(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(session) = self.current_session() else {
            return;
        };
        let sessions = &self.core.read(cx).state().sessions;
        let Some(place) = sessions.iter().position(|other| other.id == session) else {
            return;
        };
        if let Some(to) = shifted(place, sessions.len(), forward) {
            self.move_session(&session, to, cx);
        }
    }

    pub fn move_session(&mut self, session: &SessionId, to: usize, cx: &mut Context<Self>) {
        let sessions = &self.core.read(cx).state().sessions;
        let ids: Vec<_> = sessions.iter().map(|other| other.id.clone()).collect();
        let before = before(&ids, session, to);
        self.core.update(cx, |core, cx| {
            core.act(cx, |rex| rex.move_session(session, before.as_ref()))
        });
    }

    /// Sends the current tabs to the next session, or to the one before, and follows them.
    pub fn send_tabs(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some((from, tabs)) = self.current_tabs(cx) else {
            return;
        };
        let sessions = self.core.read(cx).state().sessions.clone();
        let Some(place) = sessions.iter().position(|other| other.id == from) else {
            return;
        };
        let to = sessions[step(place, sessions.len(), forward)].id.clone();
        if to == from {
            return;
        }
        self.core.update(cx, |core, cx| {
            for tab in &tabs {
                core.act(cx, |rex| rex.transfer_window(&from, tab, &to, None, true));
            }
        });
        self.show_session(&to, cx);
    }

    /// Collapses every session but the current one in the sidebar, or opens them all.
    pub fn collapse_others(&mut self, collapsed: bool, cx: &mut Context<Self>) {
        let current = self.current_session();
        let sessions = self.core.read(cx).state().sessions.clone();
        for session in sessions
            .iter()
            .filter(|session| Some(&session.id) != current.as_ref())
        {
            self.set_collapsed(&session.id, collapsed, cx);
        }
        if let Some(current) = current {
            self.set_collapsed(&current, false, cx);
        }
    }
}

/// The place after this one, or before it, going around at the ends.
fn step(place: usize, count: usize, forward: bool) -> usize {
    match forward {
        true => (place + 1) % count,
        false => (place + count - 1) % count,
    }
}

/// One place further, or `None` at the end.
fn shifted(place: usize, count: usize, forward: bool) -> Option<usize> {
    match forward {
        true => Some(place + 1).filter(|place| *place < count),
        false => place.checked_sub(1),
    }
}

/// What comes just after `id` once it is at the place `to`. The server moves things that way.
fn before<T: PartialEq + Clone>(ids: &[T], id: &T, to: usize) -> Option<T> {
    ids.iter().filter(|other| *other != id).nth(to).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_go_around() {
        assert_eq!(step(2, 3, true), 0);
        assert_eq!(step(0, 3, false), 2);
        assert_eq!(step(0, 1, true), 0);
        assert_eq!(shifted(2, 3, true), None);
        assert_eq!(shifted(0, 3, false), None);
        assert_eq!(shifted(1, 3, true), Some(2));
    }

    #[test]
    fn a_place_becomes_the_neighbour_after_it() {
        let ids = ["a", "b", "c"];
        assert_eq!(before(&ids, &"a", 0), Some("b"));
        assert_eq!(before(&ids, &"a", 1), Some("c"));
        assert_eq!(before(&ids, &"a", 2), None);
        assert_eq!(before(&ids, &"c", 0), Some("a"));
    }
}
