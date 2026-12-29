//! Moving and stepping through tabs and sessions.

use super::{Named, Workspace};
use dinorex_ui::Settings;
use gpui::{App, Context};
use rex_client::{SessionId, WindowId};

impl Workspace {
    /// The tab an action is about: the one of the target, else the one on screen.
    pub fn current_tab(&self, cx: &App) -> Option<(SessionId, WindowId)> {
        if let Some(Named::Tab(session, tab)) = &self.target {
            return Some((session.clone(), tab.clone()));
        }
        let session = self.find(&self.current_session()?, cx)?;
        let tab = match &self.target {
            Some(Named::Pane(_, pane)) => session.window_of(pane),
            _ if Some(&session.id) == self.session.as_ref() => self.tab(&session),
            _ => session.active(),
        };
        Some((session.id.clone(), tab?.id.clone()))
    }

    pub fn current_session(&self) -> Option<SessionId> {
        let target = self.target.as_ref().map(Named::session);
        target.or(self.session.as_ref()).cloned()
    }

    /// The current tab with the ones picked with it. The tab of a named pane is alone.
    pub fn current_tabs(&self, cx: &App) -> Option<(SessionId, Vec<WindowId>)> {
        let (session, tab) = self.current_tab(cx)?;
        if !matches!(self.target, None | Some(Named::Tab(..))) {
            return Some((session, vec![tab]));
        }
        let tabs = self.tabs_of(&session, cx);
        let around = self.selection.around(&tab, &tabs);
        Some((session, around))
    }

    pub(super) fn tabs_of(&self, session: &SessionId, cx: &App) -> Vec<WindowId> {
        let session = self.find(session, cx);
        let windows = session.iter().flat_map(|session| &session.windows);
        windows.map(|window| window.id.clone()).collect()
    }

    /// Every tab in the order of the screen. A sidebar shows the tabs of all the sessions.
    pub fn tabs_on_screen(&self, cx: &App) -> Vec<(SessionId, WindowId)> {
        let sidebar = Settings::get(cx).toolbar_placement.is_sidebar();
        let state = self.core.read(cx).state();
        let current = self.current_session();
        let shown = |id: &SessionId| {
            Some(id) == current.as_ref() || (sidebar && !self.is_collapsed(id, cx))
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
        if self.activity_popup().is_some() {
            return self.step_list(forward, cx);
        }
        let tabs = self.tabs_on_screen(cx);
        let current = self.current_tab(cx);
        let place = tabs.iter().position(|tab| Some(tab) == current.as_ref());
        if let Some(place) = place {
            let (session, tab) = &tabs[step(place, tabs.len(), forward)];
            self.go_to(session, tab, cx);
        }
    }

    /// The tab at this place on screen: the first is 1, and the last is -1.
    pub fn tab_at(&self, place: i64, cx: &App) -> Option<(SessionId, WindowId)> {
        let mut tabs = self.tabs_on_screen(cx).into_iter();
        match place {
            -1 => tabs.next_back(),
            _ => tabs.nth(usize::try_from(place).ok()?.checked_sub(1)?),
        }
    }

    pub fn step_session(&mut self, forward: bool, cx: &mut Context<Self>) {
        let sessions = self.core.read(cx).state().sessions.clone();
        let current = self.current_session();
        let place = sessions
            .iter()
            .position(|other| Some(&other.id) == current.as_ref());
        if let Some(place) = place {
            let next = step(place, sessions.len(), forward);
            self.show_session(&sessions[next].id, cx);
        }
    }

    /// Moves the current tabs one place left or right.
    pub fn shift_tabs(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some((session, tabs)) = self.current_tabs(cx) else {
            return;
        };
        let Some(before) = shifted(&self.tabs_of(&session, cx), &tabs, forward) else {
            return;
        };
        self.core.update(cx, |core, cx| {
            for tab in &tabs {
                core.act(cx, |rex| rex.move_window(&session, tab, before.as_ref()));
            }
        });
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
        let ids = self.sessions(cx);
        if let Some(before) = shifted(&ids, std::slice::from_ref(&session), forward) {
            self.put_session(&session, before.as_ref(), cx);
        }
    }

    pub fn move_session(&mut self, session: &SessionId, to: usize, cx: &mut Context<Self>) {
        let before = before(&self.sessions(cx), session, to);
        self.put_session(session, before.as_ref(), cx);
    }

    fn put_session(
        &mut self,
        session: &SessionId,
        before: Option<&SessionId>,
        cx: &mut Context<Self>,
    ) {
        self.core.update(cx, |core, cx| {
            core.act(cx, |rex| rex.move_session(session, before))
        });
    }

    fn sessions(&self, cx: &App) -> Vec<SessionId> {
        let sessions = &self.core.read(cx).state().sessions;
        sessions.iter().map(|session| session.id.clone()).collect()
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
        self.send_tabs_to(from, tabs, &to, cx);
    }

    /// Collapses every session but this one in the sidebar, or opens them all.
    pub fn collapse_others(
        &mut self,
        kept: Option<&SessionId>,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) {
        let sessions = self.core.read(cx).state().sessions.clone();
        for session in sessions.iter() {
            let is_kept = Some(&session.id) == kept;
            self.set_collapsed(&session.id, collapsed && !is_kept, cx);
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

/// What comes just after these things once they are one place further. `None` when they are at the
/// end already.
fn shifted<T: PartialEq + Clone>(ids: &[T], moved: &[T], forward: bool) -> Option<Option<T>> {
    let is_moved = |id: &T| moved.contains(id);
    if forward {
        let last = ids.iter().rposition(is_moved)?;
        (last + 1 < ids.len()).then(|| ids.get(last + 2).cloned())
    } else {
        let first = ids.iter().position(is_moved)?;
        Some(Some(ids[first.checked_sub(1)?].clone()))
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
    }

    #[test]
    fn things_move_one_place_together() {
        let ids = ["a", "b", "c", "d"];
        assert_eq!(shifted(&ids, &["b"], true), Some(Some("d")));
        assert_eq!(shifted(&ids, &["b", "c"], true), Some(None));
        assert_eq!(shifted(&ids, &["b", "c"], false), Some(Some("a")));
        assert_eq!(shifted(&ids, &["d"], true), None);
        assert_eq!(shifted(&ids, &["a", "c"], false), None);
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
