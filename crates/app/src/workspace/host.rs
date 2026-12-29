//! The host that the window shows. Only one at a time: its sessions, tabs and panes are the ones
//! that every action is about.

use super::{Selection, Workspace};
use crate::core::Core;
use crate::hosts::{self, HostId};
use gpui::{App, Context, Entity, Window};
use rex_client::{SessionId, WindowId};

/// What the window showed of a host, to find it again when the user comes back.
#[derive(Default)]
pub(super) struct Left {
    session: Option<SessionId>,
    tab: Option<WindowId>,
    recent: Vec<SessionId>,
}

impl Workspace {
    pub fn host<'a>(&self, cx: &'a App) -> &'a HostId {
        self.core.read(cx).host()
    }

    /// Shows the sessions of this host. Without session, the one that was on screen the last time.
    pub fn enter_host(&mut self, host: &HostId, window: &mut Window, cx: &mut Context<Self>) {
        if self.only_tab {
            return;
        }
        let core = hosts::get(host, cx).and_then(|host| host.core.clone());
        if let Some(core) = core.filter(|core| *core != self.core) {
            self.change_core(core, window, cx);
        }
    }

    /// Shows a session of a host, or a tab of it.
    pub fn go_to_host(
        &mut self,
        host: &HostId,
        session: &SessionId,
        tab: Option<&WindowId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.enter_host(host, window, cx);
        if self.host(cx) != host {
            return;
        }
        match tab {
            Some(tab) => self.go_to(session, tab, cx),
            None => self.show_session(session, cx),
        }
    }

    fn change_core(&mut self, core: Entity<Core>, window: &mut Window, cx: &mut Context<Self>) {
        self.close_popup(window, cx);
        self.stop_sequence(cx);
        let before = self.core.read(cx).host().clone();
        let next = core.read(cx).host().clone();
        self._core = Self::observe_core(&core, window, cx);
        self.core = core;
        let left = Left {
            session: self.session.take(),
            tab: self.tab.take(),
            recent: std::mem::take(&mut self.recent),
        };
        self.left.insert(before, left);
        let back = self.left.remove(&next).unwrap_or_default();
        self.session = back.session;
        self.tab = back.tab;
        self.recent = back.recent;
        // All of it was about the other host, and its ids mean nothing here.
        self.selection = Selection::default();
        self.awaited = None;
        self.sent = None;
        self.server = None;
        self.target = None;
        self.asked = None;
        self.asking = None;
        self.undoable = None;
        self.visited = None;
        self.follow(window, cx);
    }

    pub(super) fn observe_core(
        core: &Entity<Core>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Subscription {
        cx.observe_in(core, window, |this, _, window, cx| this.follow(window, cx))
    }

    /// The host on screen can be disconnected, removed, or connected again.
    pub(super) fn follow_hosts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let host = self.host(cx).clone();
        let core = hosts::get(&host, cx).and_then(|host| host.core.clone());
        match core.or_else(|| hosts::here(cx).cloned()) {
            Some(core) if core != self.core => self.change_core(core, window, cx),
            _ => cx.notify(),
        }
    }
}
