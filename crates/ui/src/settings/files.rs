//! Files that the user can also edit: written safely, and watched.

use futures::channel::mpsc::{Receiver, Sender, channel};
use rustix::fd::OwnedFd;
use rustix::fs::inotify::{self, ReadFlags, WatchFlags};
use std::io::{self, Write};
use std::mem::MaybeUninit;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How often to look for a watched folder that is gone.
const LOOK_AGAIN: Duration = Duration::from_secs(2);

/// `~/.config/dinorex`, where the files of the user are.
pub fn config_folder() -> Option<PathBuf> {
    Some(folder("XDG_CONFIG_HOME", ".config")?.join("dinorex"))
}

/// A folder of the user, from its variable or from its usual place.
pub fn folder(variable: &str, usual: &str) -> Option<PathBuf> {
    match std::env::var_os(variable).filter(|folder| !folder.is_empty()) {
        Some(folder) => Some(PathBuf::from(folder)),
        None => Some(PathBuf::from(std::env::var_os("HOME")?).join(usual)),
    }
}

/// `None` when there is no file.
pub fn read(path: &Path) -> io::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Writes beside, then renames: a crash never leaves half a file. A link stays a link.
pub fn write_safely(path: &Path, text: &str) -> io::Result<()> {
    let path = real_path(path);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".new");
    let draft = path.with_file_name(name);
    let written = write_through(&draft, &path, text);
    if written.is_err() {
        // On a full disk, a part of it would stay.
        let _ = std::fs::remove_file(draft);
    }
    written
}

fn write_through(draft: &Path, path: &Path, text: &str) -> io::Result<()> {
    let mut file = std::fs::File::create(draft)?;
    if let Ok(before) = std::fs::metadata(path) {
        file.set_permissions(before.permissions())?;
    }
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    std::fs::rename(draft, path)
}

/// Where the links end, even if nothing is there yet.
fn real_path(path: &Path) -> PathBuf {
    let mut path = path.to_owned();
    // As many as Linux follows.
    for _ in 0..40 {
        let Ok(target) = std::fs::read_link(&path) else {
            break;
        };
        path = path.parent().unwrap_or(Path::new("")).join(target);
    }
    path
}

/// The folders to watch for a file: its own, and the one of the file when it is a link.
pub fn folders_of(path: &Path) -> Vec<PathBuf> {
    let parent = |path: &Path| path.parent().map(Path::to_owned);
    let mut folders: Vec<_> = parent(path).into_iter().collect();
    folders.extend(parent(&real_path(path)).filter(|folder| !folders.contains(folder)));
    folders
}

/// Tells when something has changed in one of the folders. Read again, and compare: the change can
/// be in another file, or in one that we wrote. All the changes that come before the last one is
/// taken count as one.
///
/// The folders and not the files: an editor often puts another file in the place of the old one.
pub fn watch(folders: &[PathBuf]) -> io::Result<Receiver<()>> {
    let (sender, receiver) = channel(0);
    for folder in folders {
        let watch = watch_folder(folder)?;
        let (folder, sender) = (folder.clone(), sender.clone());
        std::thread::spawn(move || follow_folder(&folder, watch, sender));
    }
    Ok(receiver)
}

fn watch_folder(folder: &Path) -> io::Result<OwnedFd> {
    let watch = inotify::init(inotify::CreateFlags::CLOEXEC)?;
    let changes = WatchFlags::CLOSE_WRITE
        | WatchFlags::MOVED_TO
        | WatchFlags::MOVED_FROM
        | WatchFlags::DELETE
        | WatchFlags::MOVE_SELF;
    inotify::add_watch(&watch, folder, changes)?;
    Ok(watch)
}

/// Goes on with the folder that takes the place of one that is gone.
fn follow_folder(folder: &Path, watch: OwnedFd, mut sender: Sender<()>) {
    tell_changes(watch, &mut sender);
    while !sender.is_closed() {
        std::thread::sleep(LOOK_AGAIN);
        if let Ok(watch) = watch_folder(folder) {
            // The new one can have files already.
            let _ = sender.try_send(());
            tell_changes(watch, &mut sender);
        }
    }
}

/// Ends when the folder is deleted or moved, or when nobody listens.
fn tell_changes(watch: OwnedFd, sender: &mut Sender<()>) {
    let mut buffer = [MaybeUninit::uninit(); 4096];
    let mut events = inotify::Reader::new(watch, &mut buffer);
    while let Ok(event) = events.next() {
        // It fails when the last change is not taken yet: that one is enough.
        let _ = sender.try_send(());
        let gone = ReadFlags::IGNORED | ReadFlags::MOVE_SELF;
        if event.events().intersects(gone) || sender.is_closed() {
            break;
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use futures::StreamExt;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::time::Instant;

    /// An empty folder for one test.
    pub fn test_folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("dinorex-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn a_link_stays_a_link_and_the_rights_stay() {
        let folder = test_folder("link");
        let (link, real) = (
            folder.join("settings.json"),
            folder.join("dotfiles/real.json"),
        );
        // Even when the link leads to nothing yet.
        symlink("dotfiles/real.json", &link).unwrap();
        write_safely(&link, "one").unwrap();
        assert_eq!(read(&real).unwrap().as_deref(), Some("one"));
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o600)).unwrap();
        write_safely(&link, "two").unwrap();
        assert!(link.is_symlink());
        assert_eq!(read(&real).unwrap().as_deref(), Some("two"));
        let mode = std::fs::metadata(&real).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(
            std::fs::read_dir(folder.join("dotfiles")).unwrap().count(),
            1
        );
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_change_is_told_through_a_link_too() {
        let folder = test_folder("watched");
        let (link, real) = (folder.join("a.json"), folder.join("dotfiles/a.json"));
        std::fs::create_dir(folder.join("dotfiles")).unwrap();
        symlink(&real, &link).unwrap();
        let mut changes = watch(&folders_of(&link)).unwrap();
        std::fs::write(&real, "{}").unwrap();
        futures::executor::block_on(changes.next()).unwrap();
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// The changes come from a thread.
    #[track_caller]
    fn wait(mut done: impl FnMut() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(10), "it never came");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_folder_made_again_is_followed() {
        let folder = test_folder("again");
        let mut changes = watch(std::slice::from_ref(&folder)).unwrap();
        for _ in 0..2 {
            std::fs::remove_dir(&folder).unwrap();
            wait(|| changes.try_recv().is_ok());
            std::fs::create_dir(&folder).unwrap();
            // Each write is a change, once the new folder is followed.
            wait(|| {
                std::fs::write(folder.join("a.json"), "{}").unwrap();
                changes.try_recv().is_ok()
            });
            std::fs::remove_file(folder.join("a.json")).unwrap();
            wait(|| changes.try_recv().is_err());
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn many_changes_are_told_together() {
        let folder = test_folder("many");
        let mut changes = watch(std::slice::from_ref(&folder)).unwrap();
        for index in 0..100 {
            std::fs::write(folder.join(index.to_string()), "").unwrap();
        }
        std::thread::sleep(Duration::from_millis(300));
        assert!(changes.try_recv().is_ok());
        assert!(changes.try_recv().is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn nothing_is_left_of_a_file_that_is_not_written() {
        let folder = test_folder("not-written");
        let path = folder.join("a.json");
        // The draft cannot take the place of a folder.
        std::fs::create_dir(&path).unwrap();
        assert!(write_safely(&path, "{}").is_err());
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
