//! The folder of the copies made for drags.
//!
//! A copy stays after its drag: a program can have it open, and what the user writes in it is
//! nowhere else. Each drag has a folder there, with a mark beside it that says since when the copy
//! is whole. What has changed after its mark is never removed.

use std::fs::{self, File, Metadata};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How long a copy that nobody has changed stays.
const OLD: Duration = Duration::from_secs(7 * 24 * 3600);
const MARK: &str = "whole";

/// A folder that no other drag has had, also before this run of the app.
pub fn new_folder(drags: &Path) -> PathBuf {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    drags.join(now.unwrap_or_default().as_micros().to_string())
}

/// Call it before someone else gets the copy.
pub fn mark_whole(folder: &Path) -> std::io::Result<()> {
    File::create(folder.with_extension(MARK)).map(drop)
}

/// Removes the old copies that nobody has changed.
pub fn clean(drags: &Path) {
    clean_older_than(OLD, drags);
}

fn clean_older_than(age: Duration, drags: &Path) {
    for entry in fs::read_dir(drags).into_iter().flatten().flatten() {
        let mark = entry.path();
        if mark.extension().is_none_or(|extension| extension != MARK) {
            continue;
        }
        let Ok(whole) = entry.metadata().map(|mark| changed(&mark)) else {
            continue;
        };
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let is_old = now.is_ok_and(|now| now.saturating_sub(whole) >= age);
        let folder = mark.with_extension("");
        if is_old && !has_changed(&folder, whole) {
            let _ = fs::remove_dir_all(&folder);
            let _ = fs::remove_file(&mark);
        }
    }
}

/// When the system saw the last change. The date of a file can be the one it has on its server.
fn changed(file: &Metadata) -> Duration {
    Duration::new(file.ctime() as u64, file.ctime_nsec() as u32)
}

/// Whether a file in there has changed since. What cannot be read could have.
fn has_changed(path: &Path, since: Duration) -> bool {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return true;
    };
    if !metadata.is_dir() {
        return changed(&metadata) > since;
    }
    let Ok(mut entries) = fs::read_dir(path) else {
        return true;
    };
    entries.any(|entry| entry.map_or(true, |entry| has_changed(&entry.path(), since)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_old_copies_that_nobody_changed_go_away() {
        let drags = std::env::temp_dir().join(format!("dinorex-drags-{}", std::process::id()));
        let copy = |name: &str| {
            let folder = drags.join(name);
            fs::create_dir_all(folder.join("project")).unwrap();
            let file = folder.join("project/a.txt");
            fs::write(&file, "from the server").unwrap();
            file
        };
        let (untouched, edited, added) = (copy("1"), copy("2"), copy("3"));
        let unfinished = copy("4");
        for name in ["1", "2", "3"] {
            mark_whole(&drags.join(name)).unwrap();
        }
        // The clock of files goes by small steps.
        std::thread::sleep(Duration::from_millis(30));
        fs::write(&edited, "mine").unwrap();
        // As a copy from elsewhere, with an old date.
        let new = added.with_file_name("b.txt");
        fs::write(&new, "mine").unwrap();
        let file = File::options().write(true).open(&new).unwrap();
        file.set_modified(UNIX_EPOCH).unwrap();

        clean(&drags);
        assert!(untouched.exists(), "it is not old");
        clean_older_than(Duration::ZERO, &drags);
        assert!(!untouched.exists());
        assert_eq!(fs::read_to_string(&edited).unwrap(), "mine");
        assert!(new.exists() && added.exists() && unfinished.exists());
        assert!(!drags.join("1").exists() && !drags.join("1.whole").exists());
        fs::remove_dir_all(&drags).unwrap();
    }

    #[test]
    fn each_drag_has_its_own_folder() {
        let drags = Path::new("/drags");
        let first = new_folder(drags);
        std::thread::sleep(Duration::from_millis(1));
        assert_ne!(first, new_folder(drags));
    }
}
