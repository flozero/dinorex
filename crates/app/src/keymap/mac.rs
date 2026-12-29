//! What the Command key of a Mac means on this keyboard.
//!
//! One `init.lua` is often used by the Mac app and by this one. A shortcut with `cmd` works here
//! with these keys:
//!
//! 1. A key that is a default shortcut of the Mac app is the same shortcut here: `cmd+t` is
//!    `alt+t`, `cmd+f` is `ctrl+shift+f`, `cmd+1` is `ctrl+shift+1`. See `defaults.rs`.
//! 2. Else Command becomes Ctrl, except where a shell or a program needs that key:
//!    - `cmd` and a letter, Space, or one of `[ ] \ /` is Alt;
//!    - `cmd` and a digit, or a key without character such as an arrow, is Ctrl+Shift;
//!    - `cmd` and another sign is Ctrl;
//!    - `cmd+shift` is Ctrl+Shift, or Ctrl+Alt+Shift when the same key without Shift has
//!      Ctrl+Shift already;
//!    - `cmd+alt` is Ctrl+Alt, and so is `ctrl+cmd`. All three are Ctrl+Alt+Shift.
//! 3. The Super key works too, exactly as written. The server gives the same name to `cmd`,
//!    `super` and `win`, so the app cannot tell a Mac file from a Linux one.
//!
//! Shortcuts without `cmd` are used as they are written, and so are the ones of the file of
//! this app: they were recorded on this keyboard. Rex for Windows says nothing of `cmd` in
//! `init.lua`. In its own settings `super` is the Windows key, and its defaults follow the same
//! idea: Alt, or Ctrl+Shift, when a program needs the key.

use super::defaults::DEFAULTS;
use super::key::{Key, Mods, Name, us_character};
use std::collections::HashMap;
use std::sync::LazyLock;

/// Default shortcuts of the Mac app whose action comes later here, when their key does not follow
/// the rule. Move each one to `defaults.rs` with its action.
const LATER: [(&str, &str); 1] = [("cmd+y", "ctrl+shift+y")];

static KNOWN: LazyLock<HashMap<Key, Key>> = LazyLock::new(|| {
    let outside = DEFAULTS.iter().filter(|row| row.mode.is_none());
    let defaults = outside.filter_map(|row| Some((row.mac.as_deref()?, row.keys.as_str())));
    let mut known = HashMap::new();
    for (mac, keys) in defaults.chain(LATER) {
        let read = |text| Key::parse(text).expect("a test reads the keys of our lists");
        // The first line of a key is the main one.
        known.entry(read(mac)).or_insert(read(keys));
    }
    known
});

/// The same sequence for this keyboard. `None` when it has no Command key.
pub fn translate(keys: &[Key]) -> Option<Vec<Key>> {
    let has_command = keys.iter().any(|key| key.mods.cmd);
    has_command.then(|| keys.iter().map(translate_key).collect())
}

fn translate_key(key: &Key) -> Key {
    if !key.mods.cmd {
        return key.clone();
    }
    if let Some(known) = KNOWN.get(key) {
        return known.clone();
    }
    let Mods {
        ctrl, alt, shift, ..
    } = key.mods;
    let mods = |ctrl, alt, shift| Mods {
        ctrl,
        alt,
        shift,
        cmd: false,
    };
    let mods = match (ctrl, alt, shift) {
        (true, true, _) => mods(true, true, true),
        (true, false, shift) | (false, true, shift) => mods(true, true, shift),
        (false, false, true) => {
            let mut without_shift = key.clone();
            without_shift.mods.shift = false;
            let taken = translate_key(&without_shift).mods == mods(true, false, true);
            mods(true, taken, true)
        }
        (false, false, false) => plain(&key.name),
    };
    let name = key.name.clone();
    Key { mods, name }
}

/// Command alone with this key.
fn plain(name: &Name) -> Mods {
    let character = match name {
        Name::Char(character) => Some(*character),
        Name::Named("space") => Some(' '),
        Name::Named(_) => None,
        Name::Place(place) => us_character(place),
    };
    let is_control = |character: char| character.is_alphabetic() || " []\\/".contains(character);
    let mut mods = Mods::default();
    match character {
        Some(character) if is_control(character) => mods.alt = true,
        Some(character) if !character.is_ascii_digit() => mods.ctrl = true,
        _ => (mods.ctrl, mods.shift) = (true, true),
    }
    mods
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here(mac: &str) -> String {
        let keys = translate(&Key::parse_all(mac).unwrap()).unwrap();
        let keys: Vec<_> = keys.iter().map(ToString::to_string).collect();
        keys.join(" ")
    }

    #[test]
    fn a_default_shortcut_of_the_mac_is_the_same_one_here() {
        let expected = [
            ("cmd+t", "alt+t"),
            ("cmd+enter", "ctrl+shift+d"),
            ("shift+cmd+d", "alt+shift+d"),
            ("ctrl+cmd+f", "f11"),
            ("cmd+[Digit1]", "ctrl+shift+[Digit1]"),
            ("cmd+f", "ctrl+shift+f"),
            ("shift+cmd+c", "ctrl+shift+m"),
            ("cmd+c", "ctrl+shift+c"),
            ("shift+cmd+]", "ctrl+shift+]"),
        ];
        for (mac, keys) in expected {
            assert_eq!(here(mac), keys, "{mac}");
        }
    }

    #[test]
    fn the_other_ones_leave_ctrl_to_programs() {
        let expected = [
            ("cmd+e", "alt+e"),
            ("cmd+[KeyE]", "alt+[KeyE]"),
            ("cmd+[", "alt+["),
            ("cmd+;", "ctrl+;"),
            ("cmd+5", "ctrl+shift+5"),
            ("cmd+left", "ctrl+shift+left"),
            ("cmd+f5", "ctrl+shift+f5"),
            ("cmd+shift+e", "ctrl+shift+e"),
            ("cmd+shift+f", "ctrl+alt+shift+f"),
            ("cmd+shift+5", "ctrl+alt+shift+5"),
            ("cmd+alt+e", "ctrl+alt+e"),
            ("cmd+ctrl+e", "ctrl+alt+e"),
            ("cmd+ctrl+alt+e", "ctrl+alt+shift+e"),
        ];
        for (mac, keys) in expected {
            assert_eq!(here(mac), keys, "{mac}");
        }
    }

    #[test]
    fn each_key_of_a_sequence_is_translated() {
        assert_eq!(here("cmd+k>s"), "alt+k s");
        assert_eq!(translate(&Key::parse_all("ctrl+b>c").unwrap()), None);
    }
}
