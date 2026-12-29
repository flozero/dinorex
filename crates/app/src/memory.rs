//! What dinorex remembers from one run to the next. It is not a place for settings the user
//! writes: losing this file loses nothing important.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    pub session: Option<String>,
    pub collapsed_sessions: BTreeSet<String>,
    /// `above`, `below`, `left` or `right`.
    pub tabs: Option<String>,
    pub sidebar_width: Option<f32>,
    pub sidebar_folded: bool,
}

fn path() -> Option<PathBuf> {
    let folder = match std::env::var_os("XDG_STATE_HOME") {
        Some(folder) => PathBuf::from(folder),
        None => PathBuf::from(std::env::var_os("HOME")?).join(".local/state"),
    };
    Some(folder.join("dinorex/state.json"))
}

impl Memory {
    pub fn load() -> Self {
        let text = path().and_then(|path| std::fs::read(path).ok());
        text.and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let Some(path) = path() else { return Ok(()) };
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        // Written beside, then renamed: a crash never leaves half a file.
        let draft = path.with_extension("json.new");
        std::fs::write(&draft, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(draft, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_file_is_still_read() {
        let memory: Memory = serde_json::from_str(r#"{"session": "a", "gone": 1}"#).unwrap();
        assert_eq!(memory.session.as_deref(), Some("a"));
        assert!(!memory.sidebar_folded);
    }
}
