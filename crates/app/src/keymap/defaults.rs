//! The default shortcuts: the key of the Mac app, and ours. `docs/research/features-triage.md`
//! says why each one is what it is.
//!
//! Add a line here when an action has a default shortcut. The first line of an action is the one
//! that tooltips show.

use super::COPY_MODE;
use super::server_key::without_shift;
use crate::actions::{Call, copy_mode};
use dinorex_term_view::COPY_MODE_KEYS;
use std::sync::LazyLock;

pub struct Default {
    /// `None`: only here.
    pub mac: Option<String>,
    pub keys: String,
    pub call: Call,
    pub mode: Option<&'static str>,
}

/// All of them, with the ones of copy mode.
pub static DEFAULTS: LazyLock<Vec<Default>> = LazyLock::new(|| {
    let copy_mode = COPY_MODE_KEYS.iter().map(|(key, action)| Default {
        mac: Some(mac_key(key)),
        keys: our_key(key),
        call: copy_mode::write(*action),
        mode: Some(COPY_MODE),
    });
    LINES.iter().map(Line::read).chain(copy_mode).collect()
});

struct Line {
    mac: Option<&'static str>,
    keys: &'static str,
    action: &'static str,
    /// For Go to Tab.
    index: Option<i64>,
}

impl Line {
    fn read(&self) -> Default {
        let call = Call::from(self.action);
        Default {
            mac: self.mac.map(str::to_owned),
            keys: self.keys.to_owned(),
            call: match self.index {
                Some(index) => call.with("index", index),
                None => call,
            },
            mode: None,
        }
    }
}

/// From the names of the terminal view: `ctrl-u`, `W`, `$`. A sign stays as it is typed: it is not
/// on the same key everywhere.
fn our_key(name: &str) -> String {
    match name.chars().next() {
        Some(letter) if name.len() == 1 && letter.is_ascii_uppercase() => {
            format!("shift+{}", letter.to_ascii_lowercase())
        }
        Some(_) if name.len() == 1 => name.to_owned(),
        _ if name == "escape" => "esc".to_owned(),
        _ => name.replace('-', "+"),
    }
}

/// As the Mac app writes it: the signs by their key on a US keyboard.
fn mac_key(name: &str) -> String {
    let mut signs = name.chars().filter(|_| name.len() == 1);
    let sign = signs.next().filter(|sign| !sign.is_alphanumeric());
    match sign.map(|sign| (sign, without_shift(sign))) {
        Some((sign, key)) if sign != key => format!("shift+{key}"),
        _ => our_key(name).replace("ctrl+shift+", "shift+cmd+"),
    }
}

const fn both(mac: &'static str, keys: &'static str, action: &'static str) -> Line {
    Line {
        mac: Some(mac),
        keys,
        action,
        index: None,
    }
}

const fn ours(keys: &'static str, action: &'static str) -> Line {
    Line {
        mac: None,
        keys,
        action,
        index: None,
    }
}

const fn tab(mac: &'static str, keys: &'static str, index: i64) -> Line {
    Line {
        mac: Some(mac),
        keys,
        action: "client.tab.goto",
        index: Some(index),
    }
}

#[rustfmt::skip]
const LINES: &[Line] = &[
    both("shift+cmd+n", "ctrl+shift+n", "client.window.new"),
    both("shift+cmd+w", "ctrl+shift+w", "client.window.close"),
    both("ctrl+cmd+f", "f11", "client.window.fullscreen.toggle"),
    // Above Close Pane, which has the same key: it also closes a window without panes.
    both("cmd+w", "alt+w", "client.close"),
    both("shift+cmd+.", "ctrl+shift+.", "client.notice.dismiss"),

    both("cmd+,", "ctrl+,", "client.settings"),
    both("alt+cmd+t", "ctrl+alt+t", "client.toolbar.reveal"),
    both("alt+shift+cmd+t", "ctrl+alt+shift+t", "client.pane_header.reveal"),
    both("shift+cmd+,", "ctrl+shift+,", "client.diagnostics"),
    both("cmd+n", "alt+n", "session.new"),
    both("alt+shift+cmd+n", "ctrl+alt+shift+n", "session.new.on_host"),
    both("shift+cmd+p", "ctrl+shift+p", "client.palette.toggle"),
    both("cmd+k", "alt+k", "session.switch"),
    both("shift+cmd+t", "ctrl+shift+t", "session.undo_close"),
    both("cmd+r", "alt+r", "session.refresh"),

    both("cmd+t", "alt+t", "client.tab.new"),
    both("alt+cmd+w", "ctrl+alt+w", "client.tab.close"),
    both("alt+cmd+u", "ctrl+alt+u", "client.tab.unread"),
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

    both("cmd+y", "ctrl+shift+y", "client.quick_look"),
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
    both("alt+cmd+enter", "ctrl+alt+enter", "pane.float"),
    both("alt+cmd+m", "ctrl+alt+m", "pane.minimize_floating"),
    both("alt+shift+cmd+enter", "ctrl+alt+shift+enter", "pane.minimize_all_floating"),
    both("cmd+w", "alt+w", "pane.close"),
    // On a Mac these keys are in the Edit menu.
    both("cmd+c", "ctrl+shift+c", "pane.copy"),
    ours("copy", "pane.copy"),
    both("cmd+v", "ctrl+shift+v", "pane.paste"),
    ours("paste", "pane.paste"),
    both("cmd+x", "ctrl+shift+x", "dinorex.cut"),
    both("cmd+a", "ctrl+shift+a", "pane.select_all"),
    both("cmd+f", "ctrl+shift+f", "client.find.open"),
    both("cmd+g", "alt+g", "client.find.next"),
    both("shift+cmd+g", "ctrl+shift+g", "client.find.previous"),
    // Under Find Previous, which has the same key while the find bar is open.
    both("shift+cmd+g", "ctrl+shift+g", "pane.go_to_directory"),
    both("cmd+p", "alt+p", "pane.go_to"),
    both("ctrl+cmd+i", "ctrl+alt+i", "pane.insert_path"),
    both("cmd+up", "ctrl+shift+up", "client.prompt.previous"),
    both("cmd+down", "ctrl+shift+down", "client.prompt.next"),
    both("shift+cmd+c", "ctrl+shift+m", "pane.copy_mode.enter"),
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
    both("cmd+.", "ctrl+.", "client.sidebar.activity.toggle"),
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
        for row in DEFAULTS.iter() {
            // The server gives the keys back in this spelling.
            assert_eq!(Key::parse(&row.keys).unwrap().to_string(), row.keys);
            let mac = row.mac.as_ref();
            assert!(mac.is_none_or(|mac| Key::parse(mac).is_some()));
            let action = actions::find(&row.call.name).expect(&row.call.name);
            assert_eq!(action.check(&row.call.args), Ok(()));
        }
    }

    #[test]
    fn a_key_has_one_default_shortcut() {
        // They leave their key to another one when they cannot act.
        const SHARED: [&str; 2] = ["client.close", "client.find.previous"];
        let mut keys = HashSet::new();
        for row in DEFAULTS.iter() {
            if !SHARED.contains(&&*row.call.name) {
                let is_new = keys.insert((row.mode, &row.keys));
                assert!(is_new, "{} is there twice", row.keys);
            }
        }
    }

    #[test]
    fn copy_mode_has_the_keys_of_the_mac() {
        let find = |keys: &str| {
            let mut rows = DEFAULTS.iter().filter(|row| row.mode.is_some());
            let row = rows.find(|row| row.keys == keys).unwrap();
            row.mac.as_deref().unwrap()
        };
        assert_eq!(find("^"), "shift+6");
        assert_eq!(find("shift+w"), "shift+w");
        assert_eq!(find("/"), "/");
        assert_eq!(find("ctrl+shift+left"), "shift+cmd+left");
        assert_eq!(find("ctrl+u"), "ctrl+u");
    }
}
