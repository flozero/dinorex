//! Copies of the files of the agents, made before each change. They are never deleted.

use std::fs;
use std::io::{self, ErrorKind};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Copies these files and folders to a new folder in `kept`. `None` when none of them exists.
pub fn keep(paths: &[PathBuf], kept: &Path) -> io::Result<Option<PathBuf>> {
    let existing: Vec<_> = paths.iter().filter(|path| path.exists()).collect();
    if existing.is_empty() {
        return Ok(None);
    }
    let folder = new_folder(kept)?;
    for (index, path) in existing.into_iter().enumerate() {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        // Two agents can have a file of the same name.
        copy(path, &folder.join(format!("{}-{name}", index + 1)))?;
        let from = format!("{}\n", path.display());
        fs::write(folder.join(format!("{}-from", index + 1)), from)?;
    }
    Ok(Some(folder))
}

/// Only for the user: the settings of an agent can have keys and passwords.
fn new_folder(kept: &Path) -> io::Result<PathBuf> {
    let mut builder = fs::DirBuilder::new();
    builder.mode(0o700);
    builder.recursive(true).create(kept)?;
    builder.recursive(false);
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let now = now.unwrap_or_default().as_secs();
    let mut names = (0..).map(|count| format!("{}", now + count));
    loop {
        let folder = kept.join(names.next().unwrap_or_default());
        match builder.create(&folder) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
            Ok(()) => return Ok(folder),
        }
    }
}

fn copy(from: &Path, to: &Path) -> io::Result<()> {
    if !from.is_dir() {
        return fs::copy(from, to).map(|_| ());
    }
    fs::create_dir(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        // A link could lead anywhere, and Rex makes none.
        if !entry.file_type()?.is_symlink() {
            copy(&entry.path(), &to.join(entry.file_name()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_change_has_its_own_copies() {
        let home = std::env::temp_dir().join(format!("dinorex-keep-{}", std::process::id()));
        let (skill, settings) = (home.join("rex"), home.join("settings.json"));
        let kept = home.join("kept");
        fs::create_dir_all(&skill).unwrap();
        let paths = [skill.clone(), settings.clone(), home.join("absent")];
        assert_eq!(keep(&paths[2..], &kept).unwrap(), None);
        assert!(!kept.exists());

        fs::write(skill.join("SKILL.md"), "mine").unwrap();
        fs::write(&settings, "first").unwrap();
        let first = keep(&paths, &kept).unwrap().unwrap();
        fs::write(&settings, "second").unwrap();
        let second = keep(&paths, &kept).unwrap().unwrap();

        let read = |path: PathBuf| fs::read_to_string(path).unwrap();
        assert_eq!(read(first.join("1-rex/SKILL.md")), "mine");
        assert_eq!(read(first.join("2-settings.json")), "first");
        assert_eq!(read(second.join("2-settings.json")), "second");
        assert_eq!(
            read(first.join("2-from")),
            format!("{}\n", settings.display())
        );
        fs::remove_dir_all(home).unwrap();
    }
}
