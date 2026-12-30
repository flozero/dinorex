//! The Quick Terminal shows its own session, and no other.

use super::Workspace;
use crate::quick_terminal::LABEL;
use crate::shell::Shell;
use crate::windows;
use dinorex_ui::settings::ShownWhen;
use dinorex_ui::{Settings, ToolbarPlacement};
use gpui::{App, Context};
use rex_client::SessionId;

#[derive(Default)]
pub struct Quick {
    /// It has asked for the session, or for a tab in it.
    has_asked: bool,
}

impl Workspace {
    /// Finds the session of the panel, or makes it. False when it has ended: the panel goes with
    /// it.
    pub(super) fn follow_quick(&mut self, cx: &mut Context<Self>) -> bool {
        let state = self.core.read(cx).state().clone();
        if !self.core.read(cx).is_ready() {
            return true;
        }
        let Some(quick) = &mut self.quick else {
            return true;
        };
        if let Some(id) = &self.session {
            let shown = state.session(id);
            let has_tab = shown.is_some_and(|session| !session.windows.is_empty());
            quick.has_asked &= !has_tab;
            return has_tab || quick.has_asked;
        }
        if quick.has_asked {
            return true;
        }
        let mut sessions = state.sessions.iter();
        match sessions.find(|session| session.label == LABEL) {
            Some(session) if session.windows.is_empty() => {
                quick.has_asked = true;
                self.new_tab(&session.id, cx);
            }
            Some(session) => self.enter_session(&session.id, cx),
            None => {
                quick.has_asked = true;
                let shell = self.core.read(cx).shell(cx);
                self.create_session(Some(LABEL.to_owned()), &shell, cx);
            }
        }
        true
    }

    /// The panel stays on its session: another window shows the others.
    pub(super) fn is_only_elsewhere(&self, session: &SessionId) -> bool {
        self.quick.is_some() && self.session.as_ref().is_some_and(|own| own != session)
    }

    /// Whether this window shows tabs, in a bar or in a sidebar.
    pub fn has_tabs(&self, cx: &App) -> bool {
        if self.quick.is_none() {
            return !self.only_tab;
        }
        let tabs = self.session(cx).map_or(0, |session| session.windows.len());
        tabs > 1 && self.toolbar_shown(cx) != ShownWhen::Hidden
    }

    /// When the bar of the tabs is on screen.
    pub fn toolbar_shown(&self, cx: &App) -> ShownWhen {
        let settings = Settings::get(cx);
        match self.quick {
            Some(_) => settings.quick_terminal.toolbar,
            None => settings.toolbar_shown,
        }
    }

    /// The panel has no room for a sidebar.
    pub fn tabs_place(&self, cx: &App) -> ToolbarPlacement {
        match self.quick {
            Some(_) => ToolbarPlacement::Above,
            None => Settings::get(cx).toolbar_placement,
        }
    }
}

/// Does that in the window used last, and brings it in front.
pub(super) fn in_a_window(
    cx: &mut App,
    act: impl FnOnce(&mut Workspace, &mut Context<Workspace>) + 'static,
) {
    cx.defer(move |cx| {
        windows::show(cx);
        let window = windows::last_normal(cx).and_then(|window| window.downcast::<Shell>());
        if let Some(window) = window {
            // It fails only when the window has just closed.
            let _ = window.update(cx, |shell, _, cx| shell.workspace.update(cx, act));
        }
    });
}
