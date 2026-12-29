//! The shortcuts in use: the defaults, `init.lua` and the file of the app, merged by the server.

use super::defaults::DEFAULTS;
use super::key::{Key, readable};
use super::mac;
use super::own_file::{Own, spelled};
use crate::actions::{Args, Call};
use serde::{Deserialize, Deserializer};

/// The names of the layers that the app sends.
pub const DEFAULT: &str = "default";
/// The defaults again, with the keys of the Mac app. They never run: they only tell which ones a
/// file written for a Mac removes.
pub const MAC: &str = "mac";
/// The file of the app.
pub const SETTINGS: &str = "settings";

#[derive(Clone, Debug, PartialEq)]
pub struct Binding {
    /// What to press.
    pub keys: Vec<Key>,
    /// The keys as they were written, when they are other ones: with the Command key.
    pub written: Option<Vec<Key>>,
    pub action: String,
    pub args: Args,
    /// A layer of the app, or `init.lua:12`.
    pub source: String,
    pub mode: Option<String>,
    pub block_type: Option<String>,
}

impl Binding {
    pub fn call(&self) -> Call {
        Call {
            name: self.action.clone().into(),
            args: self.args.clone(),
        }
    }

    /// Whether the key goes to the block, that runs its action by itself.
    pub fn is_for_block(&self) -> bool {
        self.block_type.is_some()
            && self.mode.is_none()
            && self.written.is_none()
            && self.keys.len() == 1
    }

    /// The keys that the server knows for it.
    pub fn server_keys(&self) -> &[Key] {
        self.written.as_ref().unwrap_or(&self.keys)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mode {
    pub name: String,
    /// The keys it does not have do nothing.
    pub exclusive: bool,
    pub blocked: Vec<Vec<Key>>,
}

/// The first shortcuts are above the others.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keymap {
    pub bindings: Vec<Binding>,
    pub modes: Vec<Mode>,
}

/// The parts of the answer of the server that make the keymap.
#[derive(Debug, Deserialize)]
pub struct Merged {
    #[serde(default, deserialize_with = "or_default")]
    bindings: Vec<RawBinding>,
    #[serde(default, deserialize_with = "or_default")]
    modes: Vec<RawMode>,
}

#[derive(Clone, Debug, Deserialize)]
struct RawBinding {
    #[serde(default, deserialize_with = "or_default")]
    keys: Vec<String>,
    action: String,
    #[serde(default, deserialize_with = "or_default")]
    args: Args,
    #[serde(default, deserialize_with = "or_default")]
    source: String,
    mode: Option<String>,
    block_type: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawMode {
    name: String,
    #[serde(default, deserialize_with = "or_default")]
    exclusive: bool,
    #[serde(default, deserialize_with = "or_default")]
    blocked: Vec<Option<Vec<String>>>,
}

/// The server can write `null` for an empty list.
pub fn or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::deserialize(deserializer)?.unwrap_or_default())
}

impl Keymap {
    /// The defaults alone.
    pub fn defaults() -> Self {
        Merged::without_server(&Own::default()).into()
    }

    /// Without the shortcuts for other types of blocks than the one of the pane. `None` when it is
    /// the same.
    pub fn for_pane(&self, block_type: Option<&str>) -> Option<Self> {
        let is_here = |binding: &Binding| {
            let wanted = binding.block_type.as_deref();
            wanted.is_none() || wanted == block_type
        };
        if self.bindings.iter().all(is_here) {
            return None;
        }
        let mut here = self.clone();
        here.bindings.retain(is_here);
        Some(here)
    }

    pub fn mode(&self, name: &str) -> Option<&Mode> {
        self.modes.iter().find(|mode| mode.name == name)
    }

    /// The shortcuts that start with these keys, in the order to try them.
    pub fn on<'a, 'b: 'a>(
        &'b self,
        keys: &'a [Key],
        mode: Option<&'a str>,
    ) -> impl Iterator<Item = &'b Binding> + 'a {
        let is_on = move |binding: &&Binding| {
            binding.mode.as_deref() == mode && binding.keys.starts_with(keys)
        };
        self.bindings.iter().filter(is_on)
    }

    /// The keys to show for an action.
    pub fn shortcut(&self, call: &Call) -> Option<String> {
        self.keys_of(call).next().map(readable)
    }

    /// The keys of an action, the main ones first. A key that a higher layer uses for something
    /// else does not count.
    pub fn keys_of(&self, call: &Call) -> impl Iterator<Item = &[Key]> {
        let is_hidden = |binding: &Binding| {
            let above = self.bindings.iter().take_while(|other| *other != binding);
            let mut above = above.filter(|other| other.mode.is_none());
            above
                .any(|other| other.source != binding.source && are_same(&other.keys, &binding.keys))
        };
        let found = self.bindings.iter().filter(move |binding| {
            let is_it = binding.action == *call.name && binding.args == call.args;
            is_it && binding.mode.is_none() && !is_hidden(binding)
        });
        found.map(|binding| binding.keys.as_slice())
    }
}

/// Whether these are the same keys on the keyboard. A sign and a place are compared as on a US one.
fn are_same(some: &[Key], others: &[Key]) -> bool {
    let is_same = |(one, other): (&Key, &Key)| {
        one.mods == other.mods && one.name.readable() == other.name.readable()
    };
    some.len() == others.len() && some.iter().zip(others).all(is_same)
}

impl Merged {
    /// What the server would answer without `init.lua`.
    pub fn without_server(own: &Own) -> Self {
        let mut bindings = Vec::new();
        for shortcut in own.shortcuts.iter().rev() {
            bindings.push(RawBinding {
                keys: spelled(&shortcut.keys),
                action: shortcut.action.clone(),
                args: shortcut.args.clone(),
                source: SETTINGS.to_owned(),
                mode: shortcut.mode.clone(),
                block_type: None,
            });
        }
        for row in DEFAULTS.iter() {
            for (keys, source) in [(Some(&row.keys), DEFAULT), (row.mac.as_ref(), MAC)] {
                let Some(keys) = keys.map(|keys| spelled(keys)) else {
                    continue;
                };
                let is_removed = own.removed.iter().any(|removed| {
                    let action = removed.action.as_deref();
                    let is_action = action.is_none_or(|action| *action == *row.call.name);
                    is_action
                        && removed.mode.as_deref() == row.mode
                        && spelled(&removed.keys) == keys
                });
                if !is_removed {
                    bindings.push(RawBinding {
                        keys,
                        action: row.call.name.to_string(),
                        args: row.call.args.clone(),
                        source: source.to_owned(),
                        mode: row.mode.map(str::to_owned),
                        block_type: None,
                    });
                }
            }
        }
        Self {
            bindings,
            modes: Vec::new(),
        }
    }
}

impl From<Merged> for Keymap {
    fn from(merged: Merged) -> Self {
        let mut bindings = Vec::new();
        let is_default = |binding: &&RawBinding| binding.source == DEFAULT;
        for raw in &merged.bindings {
            if raw.source != MAC && raw.source != DEFAULT {
                bindings.extend(read(raw));
            }
        }
        let defaults: Vec<_> = merged.bindings.iter().filter(is_default).collect();
        // In the order of our list: the first keys of an action are the ones to show.
        for row in DEFAULTS.iter() {
            let is_row = |raw: &RawBinding, keys: &str| {
                let keys = Key::parse(keys).map(|key| key.to_string());
                raw.action == *row.call.name
                    && raw.args == row.call.args
                    && raw.mode.as_deref() == row.mode
                    && raw.keys.len() == 1
                    && raw.keys.first() == keys.as_ref()
            };
            let removed_as_mac = row.mac.as_ref().is_some_and(|mac| {
                let mut macs = merged.bindings.iter().filter(|raw| raw.source == MAC);
                !macs.any(|raw| is_row(raw, mac))
            });
            let found = defaults.iter().find(|raw| is_row(raw, &row.keys));
            if let Some(raw) = found.filter(|_| !removed_as_mac) {
                bindings.extend(read(raw));
            }
        }
        let modes = merged.modes.into_iter().map(|mode| Mode {
            blocked: mode
                .blocked
                .iter()
                .flatten()
                .flat_map(|keys| pressed(keys))
                .collect(),
            name: mode.name,
            exclusive: mode.exclusive,
        });
        Self {
            bindings,
            modes: modes.collect(),
        }
    }
}

/// The keys to press for these: the ones for this keyboard, then the ones as written.
fn pressed(keys: &[String]) -> Vec<Vec<Key>> {
    let keys: Option<Vec<_>> = keys.iter().map(|key| Key::parse(key)).collect();
    // A key from a newer version of Rex.
    let Some(keys) = keys.filter(|keys| !keys.is_empty()) else {
        return Vec::new();
    };
    mac::translate(&keys).into_iter().chain([keys]).collect()
}

/// A shortcut with the Command key is there twice: see `mac.rs`.
fn read(raw: &RawBinding) -> Vec<Binding> {
    let mut all = pressed(&raw.keys);
    if raw.source == SETTINGS && all.len() > 1 {
        all.remove(0);
    }
    if raw.block_type.is_some()
        && let Some(letter) = raw.keys.first().and_then(|key| capital(key))
    {
        // Only there a capital letter is another key.
        for keys in &mut all {
            keys[0].mods.shift |= letter;
        }
    }
    let written = all.last().cloned();
    let read = |keys: Vec<Key>| Binding {
        written: written.clone().filter(|written| *written != keys),
        keys,
        action: raw.action.clone(),
        args: raw.args.clone(),
        source: raw.source.clone(),
        mode: raw.mode.clone(),
        block_type: raw.block_type.clone(),
    };
    all.into_iter().map(read).collect()
}

/// Whether the last character is a capital letter.
fn capital(key: &str) -> Option<bool> {
    let name = key.rsplit('+').next()?;
    let mut letters = name.chars();
    let letter = letters.next().filter(|_| letters.next().is_none())?;
    Some(letter.is_uppercase())
}

/// A shortcut for tests, written `mode/keys`.
#[cfg(test)]
pub fn binding(keys: &str, action: &str) -> Binding {
    let (mode, keys) = match keys.split_once('/') {
        Some((mode, keys)) if mode.chars().all(char::is_alphabetic) => (Some(mode), keys),
        _ => (None, keys),
    };
    Binding {
        keys: Key::parse_all(keys).unwrap(),
        written: None,
        action: action.to_owned(),
        args: Args::default(),
        source: String::new(),
        mode: mode.map(str::to_owned),
        block_type: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// The answer of a server that has these shortcuts above the defaults, and without the
    /// removed keys.
    fn merged(above: Value, removed: &[&str]) -> Keymap {
        let mut bindings = above.as_array().unwrap().clone();
        for row in DEFAULTS.iter().rev() {
            for (keys, source) in [(Some(&row.keys), DEFAULT), (row.mac.as_ref(), MAC)] {
                let is_left = |keys: &&String| !removed.contains(&keys.as_str());
                let Some(keys) = keys.filter(is_left) else {
                    continue;
                };
                let keys = Key::parse(keys).unwrap().to_string();
                let Call { name, args } = &row.call;
                bindings.push(json!({
                    "keys": [keys], "action": name.as_ref(), "args": args, "source": source,
                    "mode": row.mode,
                }));
            }
        }
        let merged = json!({"bindings": bindings, "modes": null});
        serde_json::from_value::<Merged>(merged).unwrap().into()
    }

    fn actions(keymap: &Keymap, keys: &str) -> Vec<String> {
        let keys = Key::parse_all(keys).unwrap();
        let found = keymap.on(&keys, None);
        found.map(|binding| binding.action.clone()).collect()
    }

    #[test]
    fn nothing_removed_is_the_defaults() {
        assert_eq!(merged(json!([]), &[]), Keymap::defaults());
        assert_eq!(Keymap::defaults().bindings.len(), DEFAULTS.len());
        let shown = |name| Keymap::defaults().shortcut(&Call::from(name));
        assert_eq!(shown("client.tab.new").as_deref(), Some("Alt+T"));
        assert_eq!(shown("client.tab.next").as_deref(), Some("Ctrl+Tab"));
        assert_eq!(shown("pane.close").as_deref(), Some("Alt+W"));
        assert_eq!(shown("client.tab.rename"), None);
    }

    #[test]
    fn a_default_can_be_removed_by_its_mac_key_and_by_ours() {
        for keys in ["cmd+t", "alt+t"] {
            let keymap = merged(json!([]), &[keys]);
            assert!(actions(&keymap, "alt+t").is_empty(), "{keys}");
            assert_eq!(keymap.shortcut(&Call::from("client.tab.new")), None);
        }
    }

    #[test]
    fn a_mac_shortcut_comes_before_the_default_it_replaces() {
        let above = json!([{"keys": ["cmd+t"], "action": "pane.zoom", "source": "init.lua:1"}]);
        let keymap = merged(above, &[]);
        assert_eq!(actions(&keymap, "alt+t"), ["pane.zoom", "client.tab.new"]);
        assert_eq!(actions(&keymap, "cmd+t"), ["pane.zoom"]);
        assert_eq!(keymap.shortcut(&Call::from("client.tab.new")), None);
        let shown = keymap.shortcut(&Call::from("pane.zoom"));
        assert_eq!(shown.as_deref(), Some("Alt+T"));
        assert_eq!(keymap.bindings[0].server_keys()[0].to_string(), "cmd+t");
    }

    #[test]
    fn a_sign_hides_the_same_key_written_as_a_place() {
        let above = json!([
            {"keys": ["ctrl+shift+2"], "action": "pane.zoom", "source": "init.lua:1"},
        ]);
        let keymap = merged(above, &[]);
        let tab = |index: i64| keymap.shortcut(&Call::from("client.tab.goto").with("index", index));
        assert_eq!((tab(1).as_deref(), tab(2)), (Some("Ctrl+Shift+1"), None));
    }

    #[test]
    fn the_file_of_the_app_means_the_super_key() {
        let above = json!([{"keys": ["cmd+e"], "action": "pane.zoom", "source": SETTINGS}]);
        let keymap = merged(above, &[]);
        assert!(actions(&keymap, "alt+e").is_empty());
        assert_eq!(actions(&keymap, "cmd+e"), ["pane.zoom"]);
    }

    #[test]
    fn a_key_from_a_newer_server_is_left_out() {
        let above = json!([{"keys": ["hyper+t"], "action": "pane.zoom", "source": "init.lua:1"}]);
        assert_eq!(merged(above, &[]), Keymap::defaults());
    }

    #[test]
    fn a_capital_letter_is_another_key_for_a_block_only() {
        let above = json!([
            {"keys": ["G"], "action": "x.y", "source": "init.lua:1", "block_type": "x"},
            {"keys": ["Q"], "action": "pane.zoom", "source": "init.lua:2"},
        ]);
        let keymap = merged(above, &[]);
        assert_eq!(actions(&keymap, "shift+g"), ["x.y"]);
        assert_eq!(actions(&keymap, "q"), ["pane.zoom"]);
    }

    #[test]
    fn blocked_keys_are_translated_too() {
        let merged = json!({"modes": [
            {"name": "resize", "exclusive": true, "blocked": [["cmd+t"], null, ["left"]]},
        ]});
        let keymap: Keymap = serde_json::from_value::<Merged>(merged).unwrap().into();
        let blocked = &keymap.mode("resize").unwrap().blocked;
        let blocked: Vec<_> = blocked.iter().map(|keys| keys[0].to_string()).collect();
        assert_eq!(blocked, ["alt+t", "cmd+t", "left"]);
    }
}
