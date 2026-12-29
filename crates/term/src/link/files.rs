//! The files that names in a terminal can lead to.

use std::path::{Path, PathBuf};

use crate::folder::host_name;

/// The files of the machine that a terminal shows. It can be another one than this computer.
pub struct Files<'a> {
    /// Where names start: the folder of the shell.
    pub folder: &'a Path,
    /// Where `~` leads.
    pub home: Option<PathBuf>,
    /// The name of the machine, as in `file://name/path`.
    pub host: String,
    /// Whether there is something at this path. It is asked many times for one link.
    pub exists: &'a dyn Fn(&Path) -> bool,
}

impl<'a> Files<'a> {
    /// The ones of this computer.
    pub fn here(folder: &'a Path) -> Self {
        Files {
            folder,
            home: std::env::home_dir(),
            host: host_name(),
            exists: &Path::exists,
        }
    }
}
