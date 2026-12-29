use serde::Deserialize;
use serde_json::json;

use crate::ids::*;
use crate::rex::{Reply, Rex};
use crate::view::or_default;

/// What a folder of the server holds.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Folder {
    /// The whole path, also when the folder could not be read.
    pub path: String,
    /// The home folder of the terminal's program. Empty when the server does not know it.
    #[serde(default)]
    pub home: String,
    pub status: FolderStatus,
    /// In no order, hidden ones too.
    #[serde(default, deserialize_with = "or_default")]
    pub entries: Vec<Entry>,
    /// Some entries are left out. Ask again with a `prefix`.
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderStatus {
    Ok,
    Missing,
    /// It is a file, or a part of its path is.
    NotDir,
    Denied,
    #[serde(other)]
    Unknown,
}

/// A link that leads nowhere is not in the list.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Entry {
    pub name: String,
    #[serde(default)]
    pub symlink: bool,
    /// Not a folder.
    #[serde(default)]
    pub file: bool,
}

impl Rex {
    /// Lists a folder where this terminal runs. `path` starts from the folder of its program, or
    /// from `~`. Only names that start with `prefix` come. The server has no list for a block that
    /// is not a terminal, and does not give sizes.
    pub fn list_folder(
        &self,
        session: &SessionId,
        terminal: &BlockId,
        path: &str,
        prefix: &str,
    ) -> Reply<Folder> {
        let args = json!({"path": path, "prefix": prefix, "files": true});
        self.ask_block(session, terminal, "list_dir", args)
    }
}
