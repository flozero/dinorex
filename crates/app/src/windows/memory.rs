//! What dinorex remembers from one run to the next. It is not a place for settings the user
//! writes: losing this file loses nothing important.

use crate::core::Marks;
use crate::hosts::{self, HostFilter};
use dinorex_ui::{Settings, Stored, ToolbarPlacement, settings, update_settings};
use gpui::App;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    /// The windows to open again. The one used last is the last.
    pub windows: Vec<WindowMemory>,
    /// The place of the tabs, from before it was in the settings. It is no longer written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tabs: Option<String>,
    pub sidebar_width: Option<f32>,
    /// The last ones of Insert Path. The newest is the first.
    pub recent_paths: Vec<String>,
    /// What the user has seen of the programs.
    pub marks: Marks,
    /// The same for each remote host, by its id.
    pub hosts: BTreeMap<String, Marks>,
    /// The web origins that dinorex has given to the server of this computer.
    pub given_origins: Vec<String>,
    /// The onboarding has opened by itself. A file from before this was written is of a user who
    /// knows the app.
    #[serde(default = "yes")]
    pub welcomed: bool,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowMemory {
    /// The host of the session. `None` for this computer.
    pub host: Option<String>,
    pub session: Option<String>,
    pub tab: Option<String>,
    pub collapsed_sessions: BTreeSet<String>,
    pub sidebar_folded: bool,
    pub host_filter: HostFilter,
    pub fullscreen: bool,
    /// The window was made for this tab: it shows no other, and has no bar nor sidebar.
    pub only_tab: bool,
    /// The panel of the Quick Terminal. It never comes back by itself.
    #[serde(skip)]
    pub quick: bool,
}

impl WindowMemory {
    pub fn is_on(&self, host: &str) -> bool {
        self.host.as_deref().unwrap_or(hosts::HERE.as_ref()) == host
    }
}

/// `None` in tests: they must not write over the file of the user.
fn path() -> Option<PathBuf> {
    Some(state_folder()?.join("state.json"))
}

/// Where dinorex keeps what it needs from one run to the next. `None` in tests.
pub fn state_folder() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    let folder = match std::env::var_os("XDG_STATE_HOME") {
        Some(folder) => PathBuf::from(folder),
        None => PathBuf::from(std::env::var_os("HOME")?).join(".local/state"),
    };
    Some(folder.join("dinorex"))
}

/// Whether the user has settings: then they know the app.
fn has_settings() -> bool {
    let folder = settings::files::config_folder();
    folder.is_some_and(|folder| folder.join("settings.json").exists())
}

impl Memory {
    /// Call it before the app writes a file.
    pub fn load() -> Self {
        match path().filter(|path| path.exists()) {
            Some(path) => Self::read(&path),
            None => Self {
                welcomed: has_settings(),
                ..Self::default()
            },
        }
    }

    /// Puts the place of the tabs in the settings, if the user has not chosen one there.
    pub fn keep_tabs_place(&self, cx: &mut App) {
        let usual = Settings::default().toolbar_placement;
        let place = self.tabs.as_deref().map(serde_json::Value::from);
        let place = place.and_then(|place| ToolbarPlacement::read(&place));
        if let Some(place) = place.filter(|place| *place != usual)
            && Settings::get(cx).toolbar_placement == usual
        {
            update_settings(cx, |settings| settings.toolbar_placement = place);
        }
    }

    fn read(path: &Path) -> Self {
        let Ok(text) = std::fs::read(path) else {
            return Self::default();
        };
        serde_json::from_slice(&text).unwrap_or_else(|error| {
            eprintln!("dinorex: {} is not used: {error}", path.display());
            Self {
                welcomed: true,
                ..Self::default()
            }
        })
    }

    fn write(&self, path: &Path) -> std::io::Result<()> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        // Written beside, then renamed: a crash never leaves half a file.
        let draft = path.with_extension("json.new");
        let mut file = std::fs::File::create(&draft)?;
        file.write_all(&serde_json::to_vec_pretty(self)?)?;
        file.sync_all()?;
        std::fs::rename(draft, path)
    }
}

/// Writes the file on a thread of its own, one version after the other.
pub struct Saver {
    sender: Option<Sender<Memory>>,
    thread: Option<JoinHandle<()>>,
}

impl Saver {
    pub fn new() -> Self {
        match path() {
            Some(path) => Self::to(path),
            None => Self {
                sender: None,
                thread: None,
            },
        }
    }

    fn to(path: PathBuf) -> Self {
        let (sender, receiver) = channel::<Memory>();
        let thread = std::thread::spawn(move || {
            while let Ok(memory) = receiver.recv() {
                // Only the newest version matters.
                let memory = receiver.try_iter().last().unwrap_or(memory);
                if let Err(error) = memory.write(&path) {
                    eprintln!("dinorex: {} is not saved: {error}", path.display());
                }
            }
        });
        Self {
            sender: Some(sender),
            thread: Some(thread),
        }
    }

    pub fn save(&self, memory: Memory) {
        if let Some(sender) = &self.sender {
            // It fails only if the thread has panicked.
            let _ = sender.send(memory);
        }
    }

    /// Waits until the newest version is on the disk. Nothing is saved after it.
    pub fn finish(&mut self) {
        self.sender = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let name = format!("dinorex-{name}-{}", std::process::id());
        std::env::temp_dir().join(name)
    }

    fn memory(session: &str) -> Memory {
        let window = WindowMemory {
            session: Some(session.to_owned()),
            ..Default::default()
        };
        Memory {
            windows: vec![window],
            ..Default::default()
        }
    }

    #[test]
    fn the_newest_version_is_read_again() {
        let folder = folder("saver");
        let path = folder.join("dinorex/state.json");
        let mut saver = Saver::to(path.clone());
        saver.save(memory("a"));
        saver.save(memory("b"));
        saver.finish();
        assert_eq!(Memory::read(&path), memory("b"));
        assert!(!path.with_extension("json.new").exists());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_broken_file_is_not_used() {
        let folder = folder("broken");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("state.json");
        std::fs::write(&path, r#"{"windows": [{"sess"#).unwrap();
        let empty = Memory {
            welcomed: true,
            ..Memory::default()
        };
        assert_eq!(Memory::read(&path), empty);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_file_of_another_version_is_still_read() {
        let text = r#"{"tabs": "left", "gone": 1, "windows": [{"tab": "t", "gone": 1}]}"#;
        let memory: Memory = serde_json::from_str(text).unwrap();
        assert_eq!(memory.tabs.as_deref(), Some("left"));
        assert_eq!(memory.windows[0].tab.as_deref(), Some("t"));
        assert!(memory.welcomed);
    }

    #[test]
    fn a_first_run_without_a_server_still_waits_for_its_welcome() {
        let text = serde_json::to_string(&Memory::default()).unwrap();
        let memory: Memory = serde_json::from_str(&text).unwrap();
        assert!(!memory.welcomed);
    }
}
