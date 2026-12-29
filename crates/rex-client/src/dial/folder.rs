//! A folder for sockets that only this user can open.

use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// Goes away with all that is in it.
pub(super) struct PrivateFolder(PathBuf);

impl PrivateFolder {
    pub fn new() -> io::Result<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        // A short name: the path of a socket has 107 bytes at most.
        let name = format!("dinorex-{}-{number}", std::process::id());
        let parent = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
        let folder = parent.unwrap_or_else(std::env::temp_dir).join(name);
        // What a killed program with the same number left there. In the temporary folder, what
        // belongs to someone else stays, and the next line fails.
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::DirBuilder::new().mode(0o700).create(&folder)?;
        Ok(PrivateFolder(folder))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for PrivateFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
