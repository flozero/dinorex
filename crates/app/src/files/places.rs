//! The folders of this computer where copies go.

use gpui::Global;
use rex_client::BlockStatus;
use std::path::{Path, PathBuf};

pub struct Places {
    pub downloads: PathBuf,
    /// The copies made for a drag. They are only for a moment: each start of the app removes them.
    pub drags: PathBuf,
}

impl Global for Places {}

impl Places {
    pub fn of_the_user() -> Self {
        Self {
            downloads: downloads(),
            drags: drags(),
        }
    }

    /// Where the files of this machine are downloaded: `Downloads/dinorex/its name`.
    pub fn for_machine(&self, name: &str) -> PathBuf {
        self.downloads.join("dinorex").join(folder_name(name))
    }
}

fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_else(|| "/tmp".into())
}

/// The folder for downloads, as the desktop has it.
fn downloads() -> PathBuf {
    let home = home();
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    let config = config.unwrap_or_else(|| home.join(".config"));
    let folders = std::fs::read_to_string(config.join("user-dirs.dirs")).unwrap_or_default();
    download_folder(&folders, &home).unwrap_or_else(|| home.join("Downloads"))
}

/// From the lines of `user-dirs.dirs`, such as `XDG_DOWNLOAD_DIR="$HOME/Downloads"`.
fn download_folder(folders: &str, home: &Path) -> Option<PathBuf> {
    let mut lines = folders.lines().map(str::trim);
    let folder = lines.find_map(|line| line.strip_prefix("XDG_DOWNLOAD_DIR="))?;
    let folder = folder.trim_matches('"');
    match folder.strip_prefix("$HOME/") {
        Some(rest) if !rest.is_empty() => Some(home.join(rest)),
        Some(_) => None,
        None => Some(folder.into()).filter(|folder: &PathBuf| folder.is_absolute()),
    }
}

/// The machine of a block, as its shell tells it.
pub fn machine_name(status: Option<&BlockStatus>) -> String {
    let address = status.and_then(|status| status.pwd.as_deref());
    let host = address.and_then(|address| address.strip_prefix("file://")?.split('/').next());
    host.filter(|host| !host.is_empty())
        .unwrap_or("server")
        .to_owned()
}

/// The server says the name: it must not lead to another folder.
fn folder_name(name: &str) -> String {
    let is_plain = |letter: char| letter.is_ascii_alphanumeric() || "-_.".contains(letter);
    let mut plain = name.replace(|letter| !is_plain(letter), "-");
    plain.truncate(64);
    match plain.trim_start_matches('.') {
        "" => "server".to_owned(),
        plain => plain.to_owned(),
    }
}

fn drags() -> PathBuf {
    let cache = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from);
    let cache = cache.unwrap_or_else(|| home().join(".cache"));
    cache.join("dinorex").join("drags")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_desktop_says_where_downloads_go() {
        let home = Path::new("/home/me");
        let read = |folders: &str| download_folder(folders, home);
        let french = "# comment\nXDG_DOWNLOAD_DIR=\"$HOME/T\u{e9}l\u{e9}chargements\"\n";
        assert_eq!(read(french), Some(home.join("T\u{e9}l\u{e9}chargements")));
        assert_eq!(read("XDG_DOWNLOAD_DIR=\"/data\""), Some("/data".into()));
        // The desktop writes this for a folder that is not wanted.
        assert_eq!(read("XDG_DOWNLOAD_DIR=\"$HOME/\""), None);
        assert_eq!(read(""), None);
    }

    #[test]
    fn a_machine_cannot_choose_another_folder() {
        assert_eq!(folder_name("studio.local"), "studio.local");
        assert_eq!(folder_name("../../.ssh"), "-..-.ssh");
        assert_eq!(folder_name(".."), "server");
        assert_eq!(folder_name(""), "server");
    }

    #[test]
    fn the_shell_tells_the_machine() {
        let status = |pwd: &str| BlockStatus {
            pwd: Some(pwd.into()),
            ..BlockStatus::default()
        };
        assert_eq!(machine_name(Some(&status("file://studio/home"))), "studio");
        assert_eq!(machine_name(Some(&status("file:///home"))), "server");
        assert_eq!(machine_name(None), "server");
    }
}
