//! The fonts of the system, for a list where those of terminals come first.

use futures::StreamExt;
use futures::channel::mpsc::{Sender, channel};
use gpui::{App, AppContext, Global, SharedString};
use rustix::fs::inotify::{self, CreateFlags, WatchFlags};
use std::collections::BTreeSet;
use std::io;
use std::mem::MaybeUninit;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

use crate::settings::files::folder;

/// An install is often several files.
const SETTLE: Duration = Duration::from_secs(1);

/// The global with the fonts, once [`load_fonts`] has read them.
#[derive(Clone, Default)]
pub struct Fonts {
    names: Rc<[SharedString]>,
    with_emoji: Rc<[SharedString]>,
}

impl Global for Fonts {}

impl Fonts {
    /// The ones where every letter has the same width first, then the others, by name.
    pub fn names(cx: &App) -> Rc<[SharedString]> {
        let fonts = cx.try_global::<Self>();
        fonts.map_or_else(Rc::default, |fonts| fonts.names.clone())
    }

    /// The same with the fonts of emoji, for what another font does not have.
    pub fn fallbacks(cx: &App) -> Rc<[SharedString]> {
        let fonts = cx.try_global::<Self>();
        fonts.map_or_else(Rc::default, |fonts| fonts.with_emoji.clone())
    }
}

/// Reads the fonts beside the interface, with the ones that came since the start. The names come in
/// [`Fonts`].
pub fn load_fonts(cx: &mut App) {
    let text = cx.text_system().clone();
    let sorted = cx.background_spawn(async move {
        text.rescan_fonts();
        let all = text.all_font_names();
        // It takes a few milliseconds, where opening every font would take a second.
        let output = Command::new("fc-list")
            .args([":", "family", "spacing"])
            .output();
        // Without it, the list is only by name.
        let listed = output.map(|output| output.stdout).unwrap_or_default();
        sorted(all, &String::from_utf8_lossy(&listed))
    });
    cx.spawn(async move |cx| {
        let names = sorted.await;
        cx.update(|cx| {
            let with_emoji: Rc<[_]> = names.into_iter().map(SharedString::from).collect();
            let names = with_emoji.iter().filter(|name| !name.ends_with("Emoji"));
            let names = names.cloned().collect();
            cx.set_global(Fonts { names, with_emoji });
            cx.refresh_windows();
        });
    })
    .detach();
}

/// Loads the fonts again when some are installed or removed.
pub fn watch_fonts(cx: &mut App) {
    let (sender, mut changes) = channel(0);
    std::thread::spawn(move || {
        if let Err(error) = tell_changes(sender) {
            log::warn!("new fonts will wait for the settings to open: {error}");
        }
    });
    cx.spawn(async move |cx| {
        while changes.next().await.is_some() {
            cx.update(load_fonts);
        }
    })
    .detach();
}

/// Waits in one thread for all the folders. They are watched again before each word, so what comes
/// while the fonts are read is a change of its own.
fn tell_changes(mut sender: Sender<()>) -> io::Result<()> {
    let mut watch = watch_folders()?;
    let mut buffer = [MaybeUninit::uninit(); 4096];
    while !sender.is_closed() {
        inotify::Reader::new(&watch, &mut buffer).next()?;
        std::thread::sleep(SETTLE);
        watch = watch_folders()?;
        // It fails when the last word is not taken yet: that one is enough.
        let _ = sender.try_send(());
    }
    Ok(())
}

fn watch_folders() -> io::Result<rustix::fd::OwnedFd> {
    let watch = inotify::init(CreateFlags::CLOEXEC)?;
    let changes = WatchFlags::CREATE
        | WatchFlags::CLOSE_WRITE
        | WatchFlags::MOVED_TO
        | WatchFlags::MOVED_FROM
        | WatchFlags::DELETE;
    let mut folders = font_folders();
    while let Some(folder) = folders.pop() {
        if inotify::add_watch(&watch, &folder, changes).is_err() {
            continue;
        }
        let inside = std::fs::read_dir(&folder).into_iter().flatten().flatten();
        let inside = inside.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
        folders.extend(inside.map(|entry| entry.path()));
    }
    Ok(watch)
}

fn font_folders() -> Vec<PathBuf> {
    let mut folders = vec!["/usr/share/fonts".into(), "/usr/local/share/fonts".into()];
    folders.extend(folder("XDG_DATA_HOME", ".local/share").map(|data| data.join("fonts")));
    folders.extend(std::env::home_dir().map(|home| home.join(".fonts")));
    folders
}

/// `listed` has a line for each font: `Family,Other name:spacing=100`.
fn sorted(all: Vec<String>, listed: &str) -> Vec<String> {
    let mut fixed = BTreeSet::new();
    for line in listed.lines() {
        let (families, spacing) = line.split_once(":spacing=").unwrap_or((line, "0"));
        // 90 is for fonts with letters of one width and of two, 100 for one width only.
        if spacing
            .trim()
            .parse()
            .is_ok_and(|spacing: u32| spacing >= 90)
        {
            fixed.extend(families.split(',').map(|name| name.replace('\\', "")));
        }
    }
    let is_fixed = |name: &str| {
        // Some fonts do not say it.
        let says_mono = name.split(' ').any(|word| word == "Mono" || word == "Code");
        (fixed.contains(name) || says_mono) && !name.ends_with(" Propo")
    };
    let mut names: Vec<_> = all
        .into_iter()
        .filter(|name| !name.starts_with('.'))
        .collect();
    names.sort_by_cached_key(|name| (!is_fixed(name), name.to_lowercase()));
    names.dedup();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fonts_of_terminals_come_first() {
        let listed = "Hack\\-ish,Hack:spacing=100\nInter\nNerd Mono Propo:spacing=100\n";
        let all = [
            "Inter",
            "Hack-ish",
            "Arial",
            "Arial",
            ".hidden",
            "Noto Color Emoji",
            "Noto Sans Mono CJK",
            "Nerd Mono Propo",
        ];
        let names = sorted(all.map(str::to_owned).to_vec(), listed);
        let expected = [
            "Hack-ish",
            "Noto Sans Mono CJK",
            "Arial",
            "Inter",
            "Nerd Mono Propo",
            "Noto Color Emoji",
        ];
        assert_eq!(names, expected);
    }
}
