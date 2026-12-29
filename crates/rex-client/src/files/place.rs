//! Puts finished files under their names, never over something that is already there.

use std::ffi::OsStr;
use std::fs::DirBuilder;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use rustix::fs::{CWD, RenameFlags, renameat_with};

use crate::{Error, Result};

/// A folder out of sight, beside the place of the files. It goes away with what is left in it.
pub(super) struct Hidden(PathBuf);

impl Hidden {
    pub fn new(folder: &Path) -> Result<Hidden> {
        let mut number = 0;
        loop {
            let name = format!(".dinorex-{}-{number}", std::process::id());
            let path = folder.join(name);
            match DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok(Hidden(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => number += 1,
                Err(error) => return Err(Error::file(folder, &error)),
            }
        }
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            log::warn!("could not remove an unfinished copy: {}", error.kind());
        }
    }
}

/// Moves `from` into the folder under this name, or the next free one: `a.txt`, `a 2.txt`.
/// Returns its path.
pub(super) fn place(from: &Path, folder: &Path, name: &OsStr) -> Result<PathBuf> {
    let mut number = 1;
    loop {
        let to = folder.join(numbered(name, number));
        match rename_to_free(from, &to) {
            Ok(()) => return Ok(to),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => number += 1,
            Err(error) => return Err(Error::file(&to, &error)),
        }
    }
}

/// The names that the server gives too.
fn numbered(name: &OsStr, number: u32) -> PathBuf {
    let name = Path::new(name);
    if number == 1 {
        return name.to_owned();
    }
    let mut next = name.file_stem().unwrap_or_default().to_owned();
    next.push(format!(" {number}"));
    if let Some(extension) = name.extension() {
        next.push(".");
        next.push(extension);
    }
    next.into()
}

fn rename_to_free(from: &Path, to: &Path) -> io::Result<()> {
    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        Err(rustix::io::Errno::INVAL | rustix::io::Errno::NOSYS) => {}
        result => return Ok(result?),
    }
    // Some network disks have no such rename. These fail too when the name is taken.
    if from.is_dir() {
        std::fs::create_dir(to)?;
        std::fs::rename(from, to)
    } else {
        std::fs::hard_link(from, to)?;
        std::fs::remove_file(from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_goes_before_the_extension() {
        let numbered = |name: &str| numbered(OsStr::new(name), 2).display().to_string();
        assert_eq!(numbered("a.txt"), "a 2.txt");
        assert_eq!(numbered("folder"), "folder 2");
        assert_eq!(numbered(".bashrc"), ".bashrc 2");
        assert_eq!(numbered("a.tar.gz"), "a.tar 2.gz");
    }
}
