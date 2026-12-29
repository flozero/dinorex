//! Which window a click on a notification opens, and what it shows there.

use crate::core::Core;
use crate::hosts::HostId;
use crate::quick_terminal;
use crate::shell::Shell;
use crate::windows;
use gpui::{App, Entity, WindowHandle};
use rex_client::{BlockId, SessionId};

/// Shows this pane where its tab is. A pane that has closed leaves its session.
pub fn open_pane(
    core: Entity<Core>,
    session: SessionId,
    pane: BlockId,
    token: Option<String>,
    cx: &mut App,
) {
    cx.defer(move |cx| {
        let Some(shell) = window_of(&core, &session, &pane, cx) else {
            return;
        };
        bring_in_front(shell, token, cx);
        // It fails only when the window has just closed.
        let host: HostId = core.read(cx).host().clone();
        let _ = shell.update(cx, |shell, window, cx| {
            shell.workspace.update(cx, |workspace, cx| {
                workspace.enter_host(&host, window, cx);
                match workspace.has_pane(&session, &pane, cx) {
                    true => workspace.go_to_pane(&session, &pane, cx),
                    false => workspace.show_session(&session, cx),
                }
            });
        });
    });
}

pub fn open_activity(token: Option<String>, cx: &mut App) {
    cx.defer(move |cx| {
        let Some(shell) = window_with_tabs(cx) else {
            return;
        };
        bring_in_front(shell, token, cx);
        // It fails only when the window has just closed.
        let _ = shell.update(cx, |shell, window, cx| {
            shell
                .workspace
                .update(cx, |workspace, cx| workspace.show_activity(window, cx));
        });
    });
}

/// The window made for the tab, the Quick Terminal for its session, or the last one with tabs.
fn window_of(
    core: &Entity<Core>,
    session: &SessionId,
    pane: &BlockId,
    cx: &mut App,
) -> Option<WindowHandle<Shell>> {
    let host = core.read(cx).host().clone();
    let found = core.read(cx).state().session(session).cloned();
    let tab = found.as_ref().and_then(|found| found.window_of(pane));
    if found
        .as_ref()
        .is_some_and(|found| found.label == quick_terminal::LABEL)
        && quick_terminal::core(cx) == *core
        && !windows::shows_session(&host, session, cx)
    {
        quick_terminal::toggle(cx);
    }
    windows::home(&host, session, tab.map(|tab| &tab.id), cx).or_else(|| window_with_tabs(cx))
}

fn window_with_tabs(cx: &mut App) -> Option<WindowHandle<Shell>> {
    // The app may be hidden.
    if windows::count(cx) == 0 {
        windows::show(cx);
    }
    if windows::last_with_tabs(cx).is_none() {
        windows::open_one(cx);
    }
    windows::last_with_tabs(cx)
}

fn bring_in_front(shell: WindowHandle<Shell>, token: Option<String>, cx: &mut App) {
    // It fails only when the window has just closed.
    let _ = shell.update(cx, |shell, window, cx| {
        if let Some(token) = token {
            gpui_linux::set_activation_token(token);
        }
        window.activate_window();
        shell
            .workspace
            .update(cx, |workspace, cx| workspace.close_settings(window, cx));
    });
}
