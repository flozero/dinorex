//! Files that the user can also edit: written safely, and watched.

use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use rustix::fs::inotify;
use std::io::{self, Write};
use std::mem::MaybeUninit;
use std::path::{Path, PathBuf};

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
    let mut file = std::fs::File::create(&draft)?;
    if let Ok(before) = std::fs::metadata(&path) {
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

/// Tells each time something changes in one of the folders. Read again, and compare: the event can
/// be for another file, or for one that we wrote.
///
/// The folders and not the files: an editor often puts another file in the place of the old one.
pub fn watch(folders: &[PathBuf]) -> io::Result<UnboundedReceiver<()>> {
    let watch = inotify::init(inotify::CreateFlags::CLOEXEC)?;
    let changes = inotify::WatchFlags::CLOSE_WRITE
        | inotify::WatchFlags::MOVED_TO
        | inotify::WatchFlags::MOVED_FROM
        | inotify::WatchFlags::DELETE;
    for folder in folders {
        inotify::add_watch(&watch, folder, changes)?;
    }
    let (sender, receiver) = unbounded();
    std::thread::spawn(move || {
        let mut buffer = [MaybeUninit::uninit(); 4096];
        let mut events = inotify::Reader::new(watch, &mut buffer);
        while events.next().is_ok() {
            if sender.unbounded_send(()).is_err() {
                break;
            }
        }
    });
    Ok(receiver)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use futures::StreamExt;
    use std::os::unix::fs::{PermissionsExt, symlink};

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
}
