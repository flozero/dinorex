//! Windows made for one tab. The tab keeps its place in the other windows, which say where it is
//! instead of showing it. Closing its window gives it back to them.

use super::Workspace;
use crate::windows;
use gpui::{App, Context};
use rex_client::{Made, WindowId};

impl Workspace {
    /// This window was made for its tab.
    pub fn is_for_one_tab(&self) -> bool {
        self.only_tab
    }

    /// Another window was made for this tab.
    pub fn is_elsewhere(&self, tab: &WindowId, cx: &App) -> bool {
        let holder = windows::holder(self.host(cx), tab, cx);
        holder.is_some_and(|holder| holder != self.id)
    }

    /// Follows the tab wherever it goes. False when it has closed: the window goes with it.
    pub(super) fn follow_only_tab(&mut self, cx: &App) -> bool {
        let core = self.core.read(cx);
        let state = core.state();
        let Some(tab) = &self.tab else { return false };
        let mut sessions = state.sessions.iter();
        if let Some(session) = sessions.find(|session| session.window(tab).is_some()) {
            self.session = Some(session.id.clone());
            return true;
        }
        if !state.is_connected() || core.rex().made_window(tab) == Made::Waiting {
            return true;
        }
        // The last window shows the other tabs instead.
        self.only_tab = windows::count(cx) > 1;
        !self.only_tab
    }

    /// Goes to the window of the current tab.
    pub fn go_to_window(&self, cx: &mut Context<Self>) {
        let tab = self.current_tab(cx);
        if let Some(window) = tab.and_then(|(_, tab)| windows::holder(self.host(cx), &tab, cx)) {
            windows::activate(window, cx);
        }
    }

    /// Shows the current tab here, and closes the window made for it.
    pub fn restore_tab(&mut self, cx: &mut Context<Self>) {
        let Some((session, tab)) = self.current_tab(cx) else {
            return;
        };
        if let Some(window) = windows::holder(self.host(cx), &tab, cx) {
            windows::close(window, cx);
            self.go_to(&session, &tab, cx);
        }
    }
}
