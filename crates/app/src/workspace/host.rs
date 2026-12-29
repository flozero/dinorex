//! The host that the window shows. Only one at a time: its sessions, tabs and panes are the ones
//! that every action is about.

use super::floating::Floating;
use super::{Selection, Workspace};
use crate::core::Core;
use crate::hosts::{self, HostFilter, HostId};
use crate::windows;
use gpui::{App, Context, Entity, Window};
use rex_client::{SessionId, WindowId};

/// What the window showed of a host, to find it again when the user comes back.
#[derive(Default)]
pub(super) struct Left {
    session: Option<SessionId>,
    tab: Option<WindowId>,
    recent: Vec<SessionId>,
    floating: Floating,
}

impl Workspace {
    pub fn host<'a>(&self, cx: &'a App) -> &'a HostId {
        self.core.read(cx).host()
    }

    /// Whether the window can show another host. One that was made for a tab stays on it.
    pub fn can_change_host(&self) -> bool {
        !self.only_tab && self.quick.is_none()
    }

    /// Shows the sessions of this host. Without session, the one that was on screen the last time.
    /// False when the window stays on another host: what comes next must not happen here.
    #[must_use]
    pub fn enter_host(
        &mut self,
        host: &HostId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.host(cx) == host {
            return true;
        }
        let core = hosts::get(host, cx).and_then(|host| host.core.clone());
        let Some(core) = core.filter(|_| self.can_change_host()) else {
            return false;
        };
        self.change_core(core, window, cx);
        true
    }

    /// Does this on a host: here if the window can show it, else in one that can.
    pub fn on_host(
        &mut self,
        host: &HostId,
        window: &mut Window,
        cx: &mut Context<Self>,
        run: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        match self.enter_host(host, window, cx) {
            true => run(self, window, cx),
            false => windows::on_host(host.clone(), cx, run),
        }
    }

    /// Which hosts the sidebar shows, here and in the next windows.
    pub fn filter_hosts(&mut self, filter: HostFilter, cx: &mut Context<Self>) {
        self.host_filter = filter;
        self.remember(cx);
        cx.notify();
    }

    pub fn go_to_host(&mut self, host: &HostId, window: &mut Window, cx: &mut Context<Self>) {
        self.on_host(host, window, cx, |_, _, _| {});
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
            floating: std::mem::take(&mut self.floating),
        };
        self.left.insert(before, left);
        let back = self.left.remove(&next).unwrap_or_default();
        self.session = back.session;
        self.tab = back.tab;
        self.recent = back.recent;
        self.floating = back.floating;
        // All of it was about the other host, and its ids mean nothing here.
        self.selection = Selection::default();
        self.awaited = None;
        self.sent = None;
        self.server = None;
        self.target = None;
        self.asked = None;
        self.asking = None;
        self.visited = Vec::new();
        self.linked = None;
        self.follow(window, cx);
    }

    pub(super) fn observe_core(
        core: &Entity<Core>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Subscription {
        cx.observe_in(core, window, |this, _, window, cx| this.follow(window, cx))
    }

    /// The host on screen can be disconnected or removed: the window stays on it, and says so.
    /// What the user types next must never go to another computer. When the host is connected
    /// again, it has another client.
    pub(super) fn follow_hosts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.follow_host_pages(window, cx);
        let core = hosts::get(self.host(cx), cx).and_then(|host| host.core.clone());
        match core.filter(|core| *core != self.core) {
            Some(core) => self.change_core(core, window, cx),
            None => {
                self.follow_palette(window, cx);
                cx.notify();
            }
        }
    }
}
