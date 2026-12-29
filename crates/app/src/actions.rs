//! Everything the user can do, in one list: name, default shortcut and what it runs.
//!
//! Menus, tooltips and shortcuts all read this list. To add an action, add a line to `ACTIONS`.

use crate::session_popup;
use crate::workspace::{Named, Workspace};
use dinorex_term_view::{
    Copy, CopyLink, DecreaseAllFontSizes, IncreaseAllFontSizes, OpenLink, Paste, ResetAllFontSizes,
    RevealLink,
};
use dinorex_ui::Settings;
use gpui::{App, Context, InteractiveElement, KeyBinding, KeyDownEvent, SharedString, Window};
use rex_client::Toward::{self, Down, Left, Right, Up};

type Handler = fn(&mut Workspace, &mut Window, &mut Context<Workspace>);

pub struct Action {
    /// The name in settings files. It never changes.
    pub id: &'static str,
    pub title: &'static str,
    /// Written with the keys as they are on a US keyboard: `ctrl-shift-]`.
    pub keys: &'static [&'static str],
    pub run: Handler,
    /// A key held down runs it only one time.
    pub once: bool,
    /// It can ask before it closes something. Run again, it answers. The others cancel the
    /// question.
    pub asks: bool,
}

impl Action {
    const fn once(mut self) -> Self {
        self.once = true;
        self
    }

    const fn asks(mut self) -> Self {
        self.asks = true;
        self
    }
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
        once: false,
        asks: false,
    }
}

#[rustfmt::skip]
pub const ACTIONS: &[Action] = &[
    action("window.new", "New Window", &["ctrl-shift-n"], |w, _, cx| w.new_window(cx)).once(),
    action("window.close", "Close Window", &["ctrl-shift-w"], |_, window, _| window.remove_window()),
    action("window.fullscreen", "Toggle Full Screen", &["f11"], |_, window, _| window.toggle_fullscreen()).once(),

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
    action("session.refresh", "Refresh Sessions", &["alt-r"], |w, _, cx| w.core().read(cx).rex().refresh()),
    action("session.close", "Close Session", &[], |w, window, cx| w.close_current_session(window, cx)).asks(),
    action("session.undo_close", "Undo Close", &["ctrl-shift-t"], |w, _, cx| w.undo_close(cx)),

    action("tab.new", "New Tab", &["alt-t"], new_tab),
    action("tab.next", "Next Tab", &["ctrl-tab", "ctrl-shift-]"], |w, _, cx| w.step_tab(true, cx)),
    action("tab.previous", "Previous Tab", &["ctrl-shift-tab", "ctrl-shift-["], |w, _, cx| w.step_tab(false, cx)),
    action("tab.move_forward", "Move Tab Forward", &["ctrl-shift-pagedown"], |w, _, cx| w.shift_tabs(true, cx)),
    action("tab.move_backward", "Move Tab Backward", &["ctrl-shift-pageup"], |w, _, cx| w.shift_tabs(false, cx)),
    action("tab.to_next_session", "Move to Next Session", &[], |w, _, cx| w.send_tabs(true, cx)),
    action("tab.to_previous_session", "Move to Previous Session", &[], |w, _, cx| w.send_tabs(false, cx)),
    action("tab.to_new_window", "Move Tab to New Window", &[], |w, _, cx| w.tabs_to_new_window(cx)),
    action("tab.go_to_window", "Go to Window", &[], |w, _, cx| w.go_to_window(cx)),
    action("tab.restore", "Restore Tab", &[], |w, _, cx| w.restore_tab(cx)),
    action("tab.merge", "Move into Current Tab", &[], |w, _, cx| w.merge_tabs(cx)),
    action("tab.rename", "Rename Tab", &[], rename_tab),
    action("tab.close", "Close Tab", &["ctrl-alt-w"], |w, window, cx| w.close_current_tabs(window, cx)).asks().once(),
    action("tab.close_others", "Close Other Tabs", &[], |w, window, cx| w.close_other_tabs(window, cx)).asks(),
    action("tab.filter", "Filter Tabs", &["ctrl-alt-f"], |w, window, cx| w.focus_filter(window, cx)),

    action("pane.split.right", "Split Right", &["alt-d", "alt-shift-right"], |w, _, cx| split(w, Right, cx)).once(),
    action("pane.split.down", "Split Down", &["alt-shift-d", "alt-shift-down"], |w, _, cx| split(w, Down, cx)).once(),
    action("pane.split.left", "Split Left", &["alt-shift-left"], |w, _, cx| split(w, Left, cx)).once(),
    action("pane.split.up", "Split Up", &["alt-shift-up"], |w, _, cx| split(w, Up, cx)).once(),
    action("pane.split.auto", "Split Best Fit", &["ctrl-shift-d"], |w, _, cx| w.with_pane(cx, Workspace::split_best_fit)).once(),
    action("pane.focus.left", "Focus Pane Left", &["ctrl-alt-left"], |w, _, cx| w.focus_toward(Left, cx)),
    action("pane.focus.right", "Focus Pane Right", &["ctrl-alt-right"], |w, _, cx| w.focus_toward(Right, cx)),
    action("pane.focus.up", "Focus Pane Up", &["ctrl-alt-up"], |w, _, cx| w.focus_toward(Up, cx)),
    action("pane.focus.down", "Focus Pane Down", &["ctrl-alt-down"], |w, _, cx| w.focus_toward(Down, cx)),
    action("pane.focus_next", "Focus Next Pane", &["alt-]"], |w, _, cx| w.step_pane(true, cx)),
    action("pane.focus_previous", "Focus Previous Pane", &["alt-["], |w, _, cx| w.step_pane(false, cx)),
    action("pane.move.left", "Move Pane Left", &["ctrl-alt-shift-left"], |w, _, cx| move_pane(w, Left, cx)),
    action("pane.move.right", "Move Pane Right", &["ctrl-alt-shift-right"], |w, _, cx| move_pane(w, Right, cx)),
    action("pane.move.up", "Move Pane Up", &["ctrl-alt-shift-up"], |w, _, cx| move_pane(w, Up, cx)),
    action("pane.move.down", "Move Pane Down", &["ctrl-alt-shift-down"], |w, _, cx| move_pane(w, Down, cx)),
    action("pane.swap.left", "Swap Pane Left", &[], |w, _, cx| swap_pane(w, Left, cx)),
    action("pane.swap.right", "Swap Pane Right", &[], |w, _, cx| swap_pane(w, Right, cx)),
    action("pane.swap.up", "Swap Pane Up", &[], |w, _, cx| swap_pane(w, Up, cx)),
    action("pane.swap.down", "Swap Pane Down", &[], |w, _, cx| swap_pane(w, Down, cx)),
    action("pane.to_new_tab", "Move Pane to New Tab", &[], |w, _, cx| w.with_pane(cx, Workspace::pane_to_new_tab)),
    action("pane.resize.left", "Resize Pane Left", &[], |w, _, cx| w.resize_pane(Left, cx)),
    action("pane.resize.right", "Resize Pane Right", &[], |w, _, cx| w.resize_pane(Right, cx)),
    action("pane.resize.up", "Resize Pane Up", &[], |w, _, cx| w.resize_pane(Up, cx)),
    action("pane.resize.down", "Resize Pane Down", &[], |w, _, cx| w.resize_pane(Down, cx)),
    action("pane.balance", "Balance Splits", &[], |w, _, cx| w.balance(cx)),
    action("pane.zoom", "Zoom Pane", &["ctrl-shift-enter"], |w, _, cx| w.with_pane(cx, Workspace::toggle_zoom)).once(),
    // The same, as the menu of a zoomed pane says it.
    action("pane.restore", "Restore Pane", &[], |w, _, cx| w.with_pane(cx, Workspace::toggle_zoom)),
    // Floating windows come later: menus show it disabled.
    action("pane.float", "Float Pane", &[], |_, _, _| {}),
    action("pane.rename", "Rename Pane", &[], rename_pane),
    action("pane.clear", "Clear Terminal", &[], |w, _, cx| w.with_pane(cx, Workspace::clear_pane)),
    action("pane.reset", "Reset Terminal", &[], |w, _, cx| w.with_pane(cx, Workspace::reset_pane)),
    action("pane.copy_id", "Copy Block ID", &[], |w, _, cx| w.with_pane(cx, |w, _, block, cx| w.copy_pane_id(block, cx))),
    action("pane.close", "Close Pane", &["alt-w"], |w, window, cx| w.close_current_pane(window, cx)).asks().once(),
    action("pane.close_others", "Close Other Panes", &[], |w, window, cx| w.close_other_panes(window, cx)).asks(),

    // Their shortcuts are in the terminal view, which gets the key first.
    action("terminal.copy", "Copy", &[], |w, window, cx| to_terminal(w, &Copy, window, cx)),
    action("terminal.paste", "Paste", &[], |w, window, cx| to_terminal(w, &Paste, window, cx)),
    action("terminal.increase_all_font_sizes", "Increase Font Size in All Panes", &[], |w, window, cx| to_terminal(w, &IncreaseAllFontSizes, window, cx)),
    action("terminal.decrease_all_font_sizes", "Decrease Font Size in All Panes", &[], |w, window, cx| to_terminal(w, &DecreaseAllFontSizes, window, cx)),
    action("terminal.reset_all_font_sizes", "Reset Font Size in All Panes", &[], |w, window, cx| to_terminal(w, &ResetAllFontSizes, window, cx)),
    // About the link of the menu over the text.
    action("terminal.open_link", "Open Link", &[], |w, window, cx| to_terminal(w, &OpenLink, window, cx)),
    action("terminal.copy_link", "Copy Link", &[], |w, window, cx| to_terminal(w, &CopyLink, window, cx)),
    action("terminal.reveal_link", "Show in File Manager", &[], |w, window, cx| to_terminal(w, &RevealLink, window, cx)),

    action("view.toggle_sidebar", "Toggle Sidebar", &["alt-/"], |w, _, cx| w.toggle_sidebar(cx)),
    action("notice.dismiss", "Dismiss Notice", &["ctrl-shift-."], |w, _, cx| w.notices().update(cx, |notices, cx| notices.dismiss(cx))),
    action("view.toggle_layout", "Toggle Toolbar Layout", &["ctrl-shift-s"], |w, _, cx| w.toggle_placement(cx)),
];

fn to_terminal(w: &Workspace, action: &dyn gpui::Action, window: &mut Window, cx: &mut App) {
    w.take_focus(window, cx);
    window.dispatch_action(action.boxed_clone(), cx);
}

fn new_tab(w: &mut Workspace, _: &mut Window, cx: &mut Context<Workspace>) {
    match w.current_session() {
        Some(session) => w.new_tab(&session, cx),
        None => w.new_session(None, cx),
    }
}

fn split(w: &mut Workspace, toward: Toward, cx: &mut Context<Workspace>) {
    w.with_pane(cx, |w, session, block, cx| {
        w.split(session, block, toward, cx)
    });
}

fn move_pane(w: &mut Workspace, toward: Toward, cx: &mut Context<Workspace>) {
    w.with_pane(cx, |w, session, block, cx| {
        w.move_pane(session, block, toward, cx)
    });
}

fn swap_pane(w: &mut Workspace, toward: Toward, cx: &mut Context<Workspace>) {
    w.with_pane(cx, |w, session, block, cx| {
        w.swap_pane(session, block, toward, cx)
    });
}

fn rename_pane(w: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    if let Some((session, block)) = w.current_pane(cx) {
        w.start_rename(Named::Pane(session, block), window, cx);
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

/// These do nothing in a window made for one tab: what they show or move has no place there.
fn needs_tabs(id: &str) -> bool {
    const ANYWHERE: [&str; 3] = ["session.refresh", "session.undo_close", "tab.close"];
    const ONLY_THERE: [&str; 3] = [
        "pane.to_new_tab",
        "view.toggle_sidebar",
        "view.toggle_layout",
    ];
    let is_about_tabs = id.starts_with("session.") || id.starts_with("tab.");
    (is_about_tabs && !ANYWHERE.contains(&id)) || ONLY_THERE.contains(&id)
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
        .on_action(cx.listener(|this, Run(id), window, cx| {
            let action = find(id);
            if this.is_for_one_tab() && needs_tabs(id) {
                return;
            }
            if action.once && this.hold_key() {
                return;
            }
            if !action.asks {
                this.cancel_question(window, cx);
            }
            (action.run)(this, window, cx)
        }))
        .capture_key_up(cx.listener(|this, _, _, _| this.release_key()))
        .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
            let Some(place) = digit(event, window) else {
                return;
            };
            if this.sessions_are_open() {
                session_popup::choose(this, place, window, cx);
            } else if window.modifiers().shift && !this.is_for_one_tab() {
                this.cancel_question(window, cx);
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
    let modifiers = window.modifiers();
    if !modifiers.control || modifiers.alt || modifiers.platform {
        return None;
    }
    let mut key = event.keystroke.key.chars();
    let typed = key.next().filter(|_| key.next().is_none());
    let raw = gpui::raw_key();
    let without_shift = raw.and_then(|raw| raw.unshifted);
    digit_of(typed, without_shift, raw.map(|raw| raw.code))
}

/// The digit that the key types, with Shift or without, or else the one of its place. In that
/// order: a virtual keyboard can have any key at any place.
fn digit_of(
    typed: Option<char>,
    without_shift: Option<char>,
    evdev_code: Option<u32>,
) -> Option<usize> {
    let digit = |key: Option<char>| key?.to_digit(10).filter(|digit| *digit > 0);
    let from_place = |code: u32| Some(code.checked_sub(1)?).filter(|place| (1..=9).contains(place));
    let digit = digit(typed)
        .or_else(|| digit(without_shift))
        .or_else(|| from_place(evdev_code?))?;
    Some(digit as usize)
}

/// What GPUI receives for these keys: Shift is already in the character of a key without letter.
fn as_typed(keys: &'static str) -> &'static str {
    match keys {
        "ctrl-shift-]" => "ctrl-}",
        "ctrl-shift-[" => "ctrl-{",
        "ctrl-shift-." => "ctrl->",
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

    #[test]
    fn digits_are_found_on_every_layout() {
        let us = digit_of(Some('@'), Some('2'), Some(3));
        let french = digit_of(Some('2'), Some('é'), Some(3));
        let french_without_shift = digit_of(Some('é'), Some('é'), Some(3));
        assert_eq!([us, french, french_without_shift], [Some(2); 3]);
        assert_eq!(digit_of(Some('0'), Some('0'), Some(11)), None);
        assert_eq!(digit_of(Some('q'), Some('q'), Some(16)), None);
        assert_eq!(digit_of(None, None, None), None);
    }
}
