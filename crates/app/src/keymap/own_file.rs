//! The shortcuts of the app itself: `~/.config/dinorex/shortcuts.json`. They are above the ones of
//! `init.lua`. The user can edit the file by hand:
//!
//! ```json
//! {
//!   "shortcuts": [
//!     { "keys": "alt+e", "action": "pane.zoom" },
//!     { "keys": "ctrl+b>c", "action": "pane.split", "args": { "direction": "down" } }
//!   ],
//!   "removed": [{ "keys": "alt+t", "action": "client.tab.new" }]
//! }
//! ```
//!
//! A file with a mistake is never written over.

use super::key::Key;
use super::merged::{Binding, SETTINGS};
use crate::actions::{Args, Call};
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use rustix::fs::inotify;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{self, Write};
use std::mem::MaybeUninit;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Own {
    pub shortcuts: Vec<Shortcut>,
    pub removed: Vec<Removed>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shortcut {
    /// Several keys, one after the other, have `>` between them.
    pub keys: String,
    pub action: String,
    #[serde(default, skip_serializing_if = "Args::is_empty")]
    pub args: Args,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Removed {
    pub keys: String,
    /// `None`: whatever the keys do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
}

impl Own {
    /// No file is the same as an empty one. The error is a sentence for the user.
    pub fn read(path: &Path) -> Result<Self, String> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(format!("It cannot be read: {error}.")),
        };
        if text.trim().is_empty() {
            return Ok(Self::default());
        }
        let own: Self = serde_json::from_str(&text).map_err(|error| format!("{error}."))?;
        own.check()?;
        Ok(own)
    }

    /// Whether the file can be read again once this is written.
    pub fn check(&self) -> Result<(), String> {
        let keys = self.shortcuts.iter().map(|shortcut| &shortcut.keys);
        let mut keys = keys.chain(self.removed.iter().map(|removed| &removed.keys));
        match keys.find(|keys| Key::parse_all(keys).is_none()) {
            Some(keys) => Err(format!("\"{keys}\" is not a key.")),
            None => Ok(()),
        }
    }

    pub fn write(&self, path: &Path) -> io::Result<()> {
        // The file can be a link to another folder: the link stays.
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        // Written beside, then renamed: a crash never leaves half a file.
        let draft = path.with_extension("json.new");
        let mut file = std::fs::File::create(&draft)?;
        file.write_all(&serde_json::to_vec_pretty(self)?)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        std::fs::rename(draft, path)
    }

    /// These keys run this from now on.
    pub fn set(&mut self, keys: &[Key], call: &Call, mode: Option<&str>) {
        let keys = written(keys);
        self.shortcuts
            .retain(|other| !is_same(&other.keys, &keys) || other.mode.as_deref() != mode);
        let is_back = |removed: &Removed| {
            let is_action = removed.action.as_deref() == Some(&*call.name);
            is_action && is_same(&removed.keys, &keys) && removed.mode.as_deref() == mode
        };
        self.removed.retain(|removed| !is_back(removed));
        self.shortcuts.push(Shortcut {
            keys,
            action: call.name.to_string(),
            args: call.args.clone(),
            mode: mode.map(str::to_owned),
        });
    }

    /// These keys no longer run this, wherever the shortcut comes from.
    pub fn remove(&mut self, binding: &Binding) {
        let keys = written(binding.server_keys());
        if binding.source == SETTINGS {
            self.shortcuts.retain(|other| {
                let is_it = other.action == binding.action && other.mode == binding.mode;
                !(is_it && is_same(&other.keys, &keys))
            });
            return;
        }
        let removed = Removed {
            keys,
            action: Some(binding.action.clone()),
            mode: binding.mode.clone(),
        };
        if !self.removed.contains(&removed) {
            self.removed.push(removed);
        }
    }

    /// The action has its shortcuts of the defaults and of `init.lua` again.
    pub fn reset(&mut self, action: &str) {
        self.shortcuts.retain(|shortcut| shortcut.action != action);
        self.removed
            .retain(|removed| removed.action.as_deref() != Some(action));
    }

    pub fn reset_all(&mut self) {
        self.shortcuts.clear();
        self.removed.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.shortcuts.is_empty() && self.removed.is_empty()
    }

    /// Whether the user has changed something for this action.
    pub fn changes(&self, action: &str) -> bool {
        let mut shortcuts = self.shortcuts.iter();
        let mut removed = self.removed.iter();
        shortcuts.any(|shortcut| shortcut.action == action)
            || removed.any(|removed| removed.action.as_deref() == Some(action))
    }

    /// For the server.
    pub fn layer(&self) -> Value {
        let binding = |shortcut: &Shortcut| {
            json!({
                "keys": spelled(&shortcut.keys), "action": shortcut.action, "args": shortcut.args,
                "mode": shortcut.mode,
            })
        };
        let removal = |removed: &Removed| {
            json!({
                "keys": spelled(&removed.keys), "action": removed.action, "mode": removed.mode,
            })
        };
        json!({
            "name": SETTINGS,
            "bindings": self.shortcuts.iter().map(binding).collect::<Vec<_>>(),
            "removals": self.removed.iter().map(removal).collect::<Vec<_>>(),
        })
    }
}

/// `Shift+Ctrl+a > b` is `["ctrl+shift+a", "b"]` for the server.
pub fn spelled(keys: &str) -> Vec<String> {
    let keys = Key::parse_all(keys).unwrap_or_default();
    keys.iter().map(ToString::to_string).collect()
}

fn written(keys: &[Key]) -> String {
    let keys: Vec<_> = keys.iter().map(ToString::to_string).collect();
    keys.join(">")
}

fn is_same(one: &str, other: &str) -> bool {
    Key::parse_all(one) == Key::parse_all(other)
}

/// Where the file is, for the app of the user.
pub fn path() -> Option<PathBuf> {
    let folder = match std::env::var_os("XDG_CONFIG_HOME").filter(|folder| !folder.is_empty()) {
        Some(folder) => PathBuf::from(folder),
        None => PathBuf::from(std::env::var_os("HOME")?).join(".config"),
    };
    Some(folder.join("dinorex/shortcuts.json"))
}

/// Tells each time the file changes. It ends when the folder is taken away.
pub fn watch(path: &Path) -> io::Result<UnboundedReceiver<()>> {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let no_name = || io::Error::other("it is not the path of a file");
    let folder = path.parent().ok_or_else(no_name)?;
    let name = path.file_name().ok_or_else(no_name)?.to_owned();
    std::fs::create_dir_all(folder)?;
    // The folder, not the file: an editor often puts another file in its place.
    let watch = inotify::init(inotify::CreateFlags::CLOEXEC)?;
    let changes = inotify::WatchFlags::CLOSE_WRITE
        | inotify::WatchFlags::MOVED_TO
        | inotify::WatchFlags::MOVED_FROM
        | inotify::WatchFlags::DELETE;
    inotify::add_watch(&watch, folder, changes)?;
    let (sender, receiver) = unbounded();
    std::thread::spawn(move || {
        let mut buffer = [MaybeUninit::uninit(); 4096];
        let mut events = inotify::Reader::new(watch, &mut buffer);
        while let Ok(event) = events.next() {
            if event.events().contains(inotify::ReadFlags::IGNORED) {
                break;
            }
            let is_file = event
                .file_name()
                .is_some_and(|other| other.to_bytes() == name.as_encoded_bytes());
            if is_file && sender.unbounded_send(()).is_err() {
                break;
            }
        }
    });
    Ok(receiver)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::merged::{DEFAULT, binding};
    use futures::StreamExt;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("dinorex-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn keys(text: &str) -> Vec<Key> {
        Key::parse_all(text).unwrap()
    }

    #[test]
    fn a_file_is_read_and_its_mistakes_are_told() {
        let folder = folder("shortcuts");
        let path = folder.join("shortcuts.json");
        assert_eq!(Own::read(&path), Ok(Own::default()));
        let read = |text: &str| {
            std::fs::write(&path, text).unwrap();
            Own::read(&path)
        };
        let own = read(r#"{"shortcuts": [{"keys": "Alt+E", "action": "pane.zoom"}]}"#).unwrap();
        assert_eq!(own.layer()["bindings"][0]["keys"], json!(["alt+e"]));
        assert!(read(r#"{"shortcuts": ["#).unwrap_err().contains("line 1"));
        let wrong = read(r#"{"shortcuts": [{"keys": "hyper+e", "action": "a"}]}"#);
        assert_eq!(wrong.unwrap_err(), "\"hyper+e\" is not a key.");
        assert!(read(r#"{"shortcut": []}"#).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_written_file_is_seen_and_a_link_stays() {
        let folder = folder("watch");
        let (path, real) = (folder.join("shortcuts.json"), folder.join("dotfiles.json"));
        std::fs::write(&real, "").unwrap();
        std::os::unix::fs::symlink(&real, &path).unwrap();
        let mut changes = watch(&path).unwrap();
        let mut own = Own::default();
        own.set(&keys("alt+e"), &Call::from("pane.zoom"), None);
        own.write(&path).unwrap();
        futures::executor::block_on(changes.next()).unwrap();
        assert_eq!(Own::read(&path), Ok(own));
        assert!(path.is_symlink());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_shortcut_is_set_removed_and_reset() {
        let mut own = Own::default();
        own.set(&keys("alt+e"), &Call::from("pane.zoom"), None);
        own.set(&keys("Alt+E"), &Call::from("pane.close"), None);
        assert_eq!(own.shortcuts.len(), 1);
        assert_eq!(own.shortcuts[0].action, "pane.close");

        let mut mine = binding("alt+e", "pane.close");
        mine.source = SETTINGS.to_owned();
        own.remove(&mine);
        assert_eq!(own, Own::default());

        let mut default = binding("alt+t", "client.tab.new");
        default.source = DEFAULT.to_owned();
        own.remove(&default);
        own.remove(&default);
        assert_eq!(own.layer()["removals"].as_array().unwrap().len(), 1);
        // The same shortcut again takes the removal back.
        own.set(&keys("alt+t"), &Call::from("client.tab.new"), None);
        assert!(own.removed.is_empty());
        own.reset("client.tab.new");
        assert_eq!(own, Own::default());
    }
}
