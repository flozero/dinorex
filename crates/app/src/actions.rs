//! Everything the user can do, in one list: name, default shortcut and what it runs.
//!
//! Menus, tooltips and shortcuts all read this list. To add an action, add a line to `ACTIONS`.

use crate::session_popup;
use crate::workspace::{Named, Workspace};
use dinorex_ui::Settings;
use gpui::{App, Context, InteractiveElement, KeyBinding, KeyDownEvent, SharedString, Window};

type Handler = fn(&mut Workspace, &mut Window, &mut Context<Workspace>);

pub struct Action {
    /// The name in settings files. It never changes.
    pub id: &'static str,
    pub title: &'static str,
    /// Written with the keys as they are on a US keyboard: `ctrl-shift-]`.
    pub keys: &'static [&'static str],
    pub run: Handler,
}

const fn action(
    id: &'static str,
    title: &'static str,
    keys: &'static [&'static str],
    run: Handler,
) -> Action {
    Action {
        id,
        title,
        keys,
        run,
    }
}

#[rustfmt::skip]
pub const ACTIONS: &[Action] = &[
    action("session.new", "New Session", &["alt-n"], |w, _, cx| w.new_session(None, cx)),
    action("session.change", "Change Session", &["alt-k"], |w, window, cx| w.toggle_sessions(window, cx)),
    action("session.next", "Next Session", &[], |w, _, cx| w.step_session(true, cx)),
    action("session.previous", "Previous Session", &[], |w, _, cx| w.step_session(false, cx)),
    action("session.rename", "Rename Session", &[], rename_session),
    action("session.move_up", "Move Session Up", &[], |w, _, cx| w.shift_session(false, cx)),
    action("session.move_down", "Move Session Down", &[], |w, _, cx| w.shift_session(true, cx)),
    action("session.collapse", "Collapse Session", &[], |w, _, cx| collapse(w, true, cx)),
    action("session.expand", "Expand Session", &[], |w, _, cx| collapse(w, false, cx)),
    action("session.collapse_others", "Collapse Other Sessions", &[], |w, _, cx| w.collapse_others(true, cx)),
    action("session.expand_all", "Expand All Sessions", &[], |w, _, cx| w.collapse_others(false, cx)),
    action("session.refresh", "Refresh Sessions", &["alt-r"], |w, _, cx| w.core().read(cx).rex().retry_now()),
    action("session.close", "Close Session", &[], close_session),

    action("tab.new", "New Tab", &["alt-t"], new_tab),
    action("tab.next", "Next Tab", &["ctrl-tab", "ctrl-shift-]"], |w, _, cx| w.step_tab(true, cx)),
    action("tab.previous", "Previous Tab", &["ctrl-shift-tab", "ctrl-shift-["], |w, _, cx| w.step_tab(false, cx)),
    action("tab.move_forward", "Move Tab Forward", &["ctrl-shift-pagedown"], |w, _, cx| w.shift_tab(true, cx)),
    action("tab.move_backward", "Move Tab Backward", &["ctrl-shift-pageup"], |w, _, cx| w.shift_tab(false, cx)),
    action("tab.to_next_session", "Move to Next Session", &[], |w, _, cx| w.send_tabs(true, cx)),
    action("tab.to_previous_session", "Move to Previous Session", &[], |w, _, cx| w.send_tabs(false, cx)),
    action("tab.rename", "Rename Tab", &[], rename_tab),
    action("tab.close", "Close Tab", &["ctrl-alt-w"], |w, _, cx| w.close_current_tabs(cx)),
    action("tab.close_others", "Close Other Tabs", &[], |w, _, cx| w.close_other_tabs(cx)),
    action("tab.filter", "Filter Tabs", &["ctrl-alt-f"], |w, window, cx| w.focus_filter(window, cx)),

    action("pane.close", "Close", &["alt-w"], |w, _, cx| w.close_pane(cx)),

    action("view.toggle_sidebar", "Toggle Sidebar", &["alt-/"], |w, _, cx| w.toggle_sidebar(cx)),
    action("view.toggle_layout", "Toggle Toolbar Layout", &["ctrl-shift-s"], |w, _, cx| w.toggle_placement(cx)),
];

fn new_tab(w: &mut Workspace, _: &mut Window, cx: &mut Context<Workspace>) {
    match w.current_session() {
        Some(session) => w.new_tab(&session, cx),
        None => w.new_session(None, cx),
    }
}

fn close_session(w: &mut Workspace, _: &mut Window, cx: &mut Context<Workspace>) {
    if let Some(session) = w.current_session() {
        w.close_session(&session, cx);
    }
}

fn collapse(w: &mut Workspace, collapsed: bool, cx: &mut Context<Workspace>) {
    if let Some(session) = w.current_session() {
        w.set_collapsed(&session, collapsed, cx);
    }
}

fn rename_tab(w: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    if let Some((session, tab)) = w.current_tab(cx) {
        w.start_rename(Named::Tab(session, tab), window, cx);
    }
}

/// With a bar, only the session button shows the name, and only for the session on screen.
fn rename_session(w: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let Some(session) = w.current_session() else {
        return;
    };
    if !Settings::get(cx).toolbar_placement.is_sidebar() {
        w.show_session(&session, cx);
    }
    w.start_rename(Named::Session(session), window, cx);
}

/// Runs an action of the list by its id. Shortcuts and menus dispatch it.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(namespace = dinorex, no_json)]
pub struct Run(pub &'static str);

pub fn find(id: &str) -> &'static Action {
    let found = ACTIONS.iter().find(|action| action.id == id);
    found.unwrap_or_else(|| panic!("no action is called {id}"))
}

/// The first shortcut of an action, as people read it.
pub fn shortcut(id: &str) -> Option<SharedString> {
    let keys = find(id).keys.first()?;
    Some(readable(keys).into())
}

/// Where the shortcuts work: everywhere in a window that shows a workspace.
const CONTEXT: &str = "Workspace";

pub fn bind_keys(cx: &mut App) {
    let bindings = ACTIONS.iter().flat_map(|action| {
        let bind =
            |keys: &&'static str| KeyBinding::new(as_typed(keys), Run(action.id), Some(CONTEXT));
        action.keys.iter().map(bind)
    });
    cx.bind_keys(bindings);
}

/// Makes an element run the actions of its workspace.
pub fn handle_actions<E: InteractiveElement>(element: E, cx: &mut Context<Workspace>) -> E {
    element
        .key_context(CONTEXT)
        .on_action(cx.listener(|this, Run(id), window, cx| (find(id).run)(this, window, cx)))
        .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
            let Some(place) = digit(event, window) else {
                return;
            };
            if this.sessions_are_open() {
                session_popup::choose(this, place, window, cx);
            } else if window.modifiers().shift {
                this.go_to_place(place, cx);
            } else {
                return;
            }
            cx.stop_propagation();
        }))
}

/// Ctrl+Shift+1 to 9 go to a tab, and Ctrl+1 to 9 choose in the list of sessions. They are not
/// in the list above because Shift changes the key on most keyboards: `1` arrives as `!`.
fn digit(event: &KeyDownEvent, window: &Window) -> Option<usize> {
    const SHIFTED: &str = "!@#$%^&*(";
    let modifiers = window.modifiers();
    if !modifiers.control || modifiers.alt || modifiers.platform {
        return None;
    }
    let mut key = event.keystroke.key.chars();
    let (key, None) = (key.next()?, key.next()) else {
        return None;
    };
    if modifiers.shift
        && let Some(place) = SHIFTED.find(key)
    {
        return Some(place + 1);
    }
    let digit = key.to_digit(10).filter(|digit| *digit > 0)?;
    Some(digit as usize)
}

/// What GPUI receives for these keys: Shift is already in the character of a key without letter.
fn as_typed(keys: &'static str) -> &'static str {
    match keys {
        "ctrl-shift-]" => "ctrl-}",
        "ctrl-shift-[" => "ctrl-{",
        _ => keys,
    }
}

/// `ctrl-shift-pageup` is `Ctrl+Shift+Page Up`.
fn readable(keys: &str) -> String {
    let key = |key: &str| match key {
        "pageup" => "Page Up".to_owned(),
        "pagedown" => "Page Down".to_owned(),
        _ => key[..1].to_uppercase() + &key[1..],
    };
    keys.split('-').map(key).collect::<Vec<_>>().join("+")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn ids_and_shortcuts_are_unique() {
        let ids: HashSet<_> = ACTIONS.iter().map(|action| action.id).collect();
        assert_eq!(ids.len(), ACTIONS.len());
        let keys: Vec<_> = ACTIONS.iter().flat_map(|action| action.keys).collect();
        assert_eq!(keys.iter().collect::<HashSet<_>>().len(), keys.len());
    }

    #[test]
    fn shortcuts_are_readable() {
        assert_eq!(readable("ctrl-shift-]"), "Ctrl+Shift+]");
        assert_eq!(readable("ctrl-shift-pageup"), "Ctrl+Shift+Page Up");
        assert_eq!(shortcut("tab.new").unwrap(), "Alt+T");
        assert_eq!(shortcut("tab.rename"), None);
    }

    #[test]
    fn shift_is_part_of_a_typed_bracket() {
        assert_eq!(as_typed("ctrl-shift-]"), "ctrl-}");
        assert_eq!(as_typed("ctrl-shift-tab"), "ctrl-shift-tab");
    }
}
