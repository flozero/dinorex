//! The default shortcuts: the key of the Mac app, and ours. `docs/research/features-triage.md`
//! says why each one is what it is.
//!
//! Add a line here when an action has a default shortcut. The first line of an action is the one
//! that tooltips show.

use crate::actions::Call;

pub struct Default {
    /// `None`: only here.
    pub mac: Option<&'static str>,
    pub keys: &'static str,
    action: &'static str,
    /// For Go to Tab.
    index: Option<i64>,
}

impl Default {
    pub fn call(&self) -> Call {
        let call = Call::from(self.action);
        match self.index {
            Some(index) => call.with("index", index),
            None => call,
        }
    }
}

const fn both(mac: &'static str, keys: &'static str, action: &'static str) -> Default {
    Default {
        mac: Some(mac),
        keys,
        action,
        index: None,
    }
}

const fn ours(keys: &'static str, action: &'static str) -> Default {
    Default {
        mac: None,
        keys,
        action,
        index: None,
    }
}

const fn tab(mac: &'static str, keys: &'static str, index: i64) -> Default {
    Default {
        mac: Some(mac),
        keys,
        action: "client.tab.goto",
        index: Some(index),
    }
}

#[rustfmt::skip]
pub const DEFAULTS: &[Default] = &[
    both("shift+cmd+n", "ctrl+shift+n", "client.window.new"),
    both("shift+cmd+w", "ctrl+shift+w", "client.window.close"),
    both("ctrl+cmd+f", "f11", "client.window.fullscreen.toggle"),
    // Above Close Pane, which has the same key: it also closes a window without panes.
    both("cmd+w", "alt+w", "client.close"),
    both("shift+cmd+.", "ctrl+shift+.", "client.notice.dismiss"),

    both("cmd+n", "alt+n", "session.new"),
    both("cmd+k", "alt+k", "session.switch"),
    both("shift+cmd+t", "ctrl+shift+t", "session.undo_close"),
    both("cmd+r", "alt+r", "session.refresh"),

    both("cmd+t", "alt+t", "client.tab.new"),
    both("alt+cmd+w", "ctrl+alt+w", "client.tab.close"),
    both("ctrl+tab", "ctrl+tab", "client.tab.next"),
    both("shift+cmd+]", "ctrl+shift+]", "client.tab.next"),
    both("ctrl+shift+tab", "ctrl+shift+tab", "client.tab.previous"),
    both("shift+cmd+[", "ctrl+shift+[", "client.tab.previous"),
    both("ctrl+shift+up", "ctrl+shift+pageup", "client.tab.move.backward"),
    both("ctrl+shift+down", "ctrl+shift+pagedown", "client.tab.move.forward"),
    tab("cmd+[Digit1]", "ctrl+shift+[Digit1]", 1),
    tab("cmd+[Digit2]", "ctrl+shift+[Digit2]", 2),
    tab("cmd+[Digit3]", "ctrl+shift+[Digit3]", 3),
    tab("cmd+[Digit4]", "ctrl+shift+[Digit4]", 4),
    tab("cmd+[Digit5]", "ctrl+shift+[Digit5]", 5),
    tab("cmd+[Digit6]", "ctrl+shift+[Digit6]", 6),
    tab("cmd+[Digit7]", "ctrl+shift+[Digit7]", 7),
    tab("cmd+[Digit8]", "ctrl+shift+[Digit8]", 8),
    tab("cmd+[Digit9]", "ctrl+shift+[Digit9]", -1),

    both("cmd+d", "alt+d", "pane.split.right"),
    both("shift+cmd+right", "alt+shift+right", "pane.split.right"),
    both("shift+cmd+d", "alt+shift+d", "pane.split.down"),
    both("shift+cmd+down", "alt+shift+down", "pane.split.down"),
    both("shift+cmd+left", "alt+shift+left", "pane.split.left"),
    both("shift+cmd+up", "alt+shift+up", "pane.split.up"),
    both("cmd+enter", "ctrl+shift+d", "pane.split.auto"),
    both("alt+cmd+left", "ctrl+alt+left", "pane.focus.left"),
    both("alt+cmd+right", "ctrl+alt+right", "pane.focus.right"),
    both("alt+cmd+up", "ctrl+alt+up", "pane.focus.up"),
    both("alt+cmd+down", "ctrl+alt+down", "pane.focus.down"),
    both("cmd+]", "alt+]", "pane.focus_next"),
    both("cmd+[", "alt+[", "pane.focus_previous"),
    both("alt+cmd+[", "ctrl+alt+[", "client.navigate.back"),
    both("alt+cmd+]", "ctrl+alt+]", "client.navigate.forward"),
    both("alt+shift+cmd+left", "ctrl+alt+shift+left", "pane.move.left"),
    both("alt+shift+cmd+right", "ctrl+alt+shift+right", "pane.move.right"),
    both("alt+shift+cmd+up", "ctrl+alt+shift+up", "pane.move.up"),
    both("alt+shift+cmd+down", "ctrl+alt+shift+down", "pane.move.down"),
    both("shift+cmd+enter", "ctrl+shift+enter", "pane.zoom"),
    both("cmd+w", "alt+w", "pane.close"),
    // On a Mac these keys are in the Edit menu.
    both("cmd+c", "ctrl+shift+c", "pane.copy"),
    ours("copy", "pane.copy"),
    both("cmd+v", "ctrl+shift+v", "pane.paste"),
    ours("paste", "pane.paste"),
    both("cmd+x", "ctrl+shift+x", "dinorex.cut"),
    both("cmd+a", "ctrl+shift+a", "pane.select_all"),
    both("cmd+pageup", "shift+pageup", "client.scroll.page_up"),
    both("cmd+pagedown", "shift+pagedown", "client.scroll.page_down"),
    both("cmd+home", "ctrl+shift+home", "client.scroll.top"),
    both("cmd+end", "ctrl+shift+end", "client.scroll.bottom"),

    both("cmd+=", "ctrl+=", "client.font.increase"),
    both("shift+cmd+=", "ctrl+shift+=", "client.font.increase"),
    both("cmd+-", "ctrl+-", "client.font.decrease"),
    both("cmd+[Digit0]", "ctrl+[Digit0]", "client.font.reset"),
    ours("ctrl+alt+=", "dinorex.font.increase_all"),
    ours("ctrl+alt+shift+=", "dinorex.font.increase_all"),
    ours("ctrl+alt+-", "dinorex.font.decrease_all"),
    ours("ctrl+alt+[Digit0]", "dinorex.font.reset_all"),
    both("cmd+/", "alt+/", "client.sidebar.toggle"),
    both("alt+cmd+f", "ctrl+alt+f", "client.sidebar.filter.focus"),
    both("shift+cmd+s", "ctrl+shift+s", "client.tab_style.toggle"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions;
    use crate::keymap::key::Key;
    use std::collections::HashSet;

    #[test]
    fn default_shortcuts_are_read_and_have_an_action() {
        for row in DEFAULTS {
            // The server gives the keys back in this spelling.
            let same = |keys: &str| Key::parse(keys).unwrap().to_string() == keys;
            assert!(same(row.keys), "{}", row.keys);
            assert!(row.mac.is_none_or(|mac| Key::parse(mac).is_some()));
            let call = row.call();
            let action = actions::find(&call.name).expect(row.action);
            assert_eq!(action.check(&call.args), Ok(()));
        }
    }

    #[test]
    fn a_key_has_one_default_shortcut() {
        let rows = DEFAULTS.iter().filter(|row| row.action != "client.close");
        let mut keys = HashSet::new();
        for row in rows {
            assert!(keys.insert(row.keys), "{} is there twice", row.keys);
        }
    }
}
