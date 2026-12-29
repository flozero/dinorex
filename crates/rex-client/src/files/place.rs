//! Puts finished files under their names, never over something that is already there.

use std::ffi::OsStr;
use std::fs::{DirBuilder, File, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use rustix::fs::{CWD, FlockOperation, OFlags, RenameFlags, flock, renameat_with};
use rustix::process::{Pid, getuid, test_kill_process};

use crate::{Error, Result};

/// What the name of a hidden folder starts with. The process and a number follow.
const HIDDEN: &str = ".dinorex-";

/// A folder out of sight, beside the place of the files. It goes away with what is left in it.
pub(super) struct Hidden {
    path: PathBuf,
    /// Holds a lock that ends with this process: a copy that runs is never taken for a dead one,
    /// even from a container or another computer that shares the disk.
    _lock: Option<File>,
}

impl Hidden {
    /// Also removes the ones that a killed app left there.
    pub fn new(folder: &Path) -> Result<Hidden> {
        sweep(folder);
        let mut number = 0;
        loop {
            let name = format!("{HIDDEN}{}-{number}", std::process::id());
            let path = folder.join(name);
            match DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => {
                    let _lock = lock(&path).ok();
                    return Ok(Hidden { path, _lock });
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => number += 1,
                Err(error) => return Err(Error::file(folder, &error)),
            }
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.path) {
            log::warn!("could not remove an unfinished copy: {}", error.kind());
        }
    }
}

/// Takes the lock of a hidden folder. Fails when someone has it, or when the disk has no locks.
fn lock(path: &Path) -> io::Result<File> {
    let flags = (OFlags::DIRECTORY | OFlags::NOFOLLOW).bits();
    let folder = OpenOptions::new()
        .read(true)
        .custom_flags(flags as i32)
        .open(path)?;
    flock(&folder, FlockOperation::NonBlockingLockExclusive)?;
    Ok(folder)
}

/// Removes the hidden folders of this user whose process is gone.
fn sweep(folder: &Path) {
    // The folder of the copy itself tells what is wrong with it.
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(process) = name.to_str().and_then(process_of) else {
            continue;
        };
        let is_ours = entry
            .metadata()
            .is_ok_and(|it| it.is_dir() && it.uid() == getuid().as_raw());
        let is_gone = test_kill_process(process) == Err(rustix::io::Errno::SRCH);
        if !is_ours || !is_gone {
            continue;
        }
        let Ok(_lock) = lock(&entry.path()) else {
            continue;
        };
        if let Err(error) = std::fs::remove_dir_all(entry.path()) {
            log::warn!("could not remove an old copy: {}", error.kind());
        }
    }
}

/// The process that made this hidden folder. `None` for any other name, even one that is close.
fn process_of(name: &str) -> Option<Pid> {
    let (process, number) = name.strip_prefix(HIDDEN)?.split_once('-')?;
    let (process, number): (i32, u32) = (process.parse().ok()?, number.parse().ok()?);
    let is_exact = format!("{HIDDEN}{process}-{number}") == name;
    is_exact.then(|| Pid::from_raw(process)).flatten()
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

    #[test]
    fn only_the_folders_of_dead_processes_are_removed() {
        let place = Hidden::new(&std::env::temp_dir()).unwrap();
        let folder = place.path();
        let mut process = std::process::Command::new("true").spawn().unwrap();
        process.wait().unwrap();
        let gone = process.id();
        let names = [
            format!(".dinorex-{gone}-0"),
            format!(".dinorex-{gone}-00"),
            format!(".dinorex-{gone}-0-mine"),
            format!(".dinorex-{gone}"),
            format!(".dinorex-{}-7", std::process::id()),
            format!(".dinorex-{gone}-3"),
            ".dinorex-0-0".to_owned(),
            ".dinorex--1-0".to_owned(),
        ];
        for name in &names {
            std::fs::create_dir(folder.join(name)).unwrap();
            std::fs::write(folder.join(name).join("file"), "x").unwrap();
        }
        // A link with the right name, and a file.
        std::os::unix::fs::symlink(folder.join(&names[1]), folder.join(link(gone))).unwrap();
        std::fs::write(folder.join(format!(".dinorex-{gone}-2")), "x").unwrap();
        // One whose owner runs somewhere else.
        let _busy = lock(&folder.join(&names[5])).unwrap();

        let next = Hidden::new(folder).unwrap();
        assert!(!folder.join(&names[0]).exists());
        for name in &names[1..] {
            assert!(folder.join(name).join("file").exists(), "{name}");
        }
        assert!(folder.join(link(gone)).join("file").exists());
        assert!(folder.join(format!(".dinorex-{gone}-2")).exists());
        assert!(next.path().exists());
    }

    fn link(process: u32) -> String {
        format!(".dinorex-{process}-1")
    }
}
