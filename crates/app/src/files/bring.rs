//! Copies of the files of a server, on this computer.

use super::{Place, Places, copies, name_of, places};
use crate::failure;
use crate::workspace::Workspace;
use dinorex_ui::{Notice, NoticeKind};
use gpui::{App, AppContext, Context, Global};
use rex_client::Error;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The copies made to open a file, to replace them when the file is opened again.
#[derive(Default)]
struct Opened(HashMap<(PathBuf, PathBuf), Copy>);

impl Global for Opened {}

#[derive(Clone)]
struct Copy {
    path: PathBuf,
    changed: Option<SystemTime>,
}

impl Copy {
    fn new(path: PathBuf) -> Self {
        Self {
            changed: changed(&path),
            path,
        }
    }

    /// Nobody has written in it since.
    fn is_untouched(&self) -> bool {
        self.changed.is_some() && self.changed == changed(&self.path)
    }
}

fn changed(path: &Path) -> Option<SystemTime> {
    std::fs::symlink_metadata(path).ok()?.modified().ok()
}

/// Puts a new copy where the last one was, unless someone has changed that one.
fn replace(old: Option<Copy>, new: PathBuf) -> PathBuf {
    match old {
        Some(old) if old.is_untouched() && std::fs::rename(&new, &old.path).is_ok() => old.path,
        _ => new,
    }
}

impl Workspace {
    fn folder_for(&self, place: &Place, cx: &App) -> PathBuf {
        let state = self.core().read(cx).state();
        let status = state.blocks.get(&place.block);
        let name = places::machine_name(status.map(|status| &**status));
        cx.global::<Places>().for_machine(&name)
    }

    /// Copies something of the server into a folder of this computer. `None` when it was cancelled
    /// or has failed: the user knows then.
    pub(super) fn bring(
        &self,
        place: &Place,
        path: &str,
        folder: PathBuf,
        cx: &App,
    ) -> impl AsyncFnOnce(&mut gpui::AsyncApp) -> Option<PathBuf> + use<> {
        let rex = self.core().read(cx).rex().clone();
        let (place, path) = (place.clone(), path.to_owned());
        async move |cx| {
            let made = {
                let folder = folder.clone();
                cx.background_spawn(async move { std::fs::create_dir_all(folder) })
            };
            if let Err(error) = made.await {
                let why = format!("{} cannot be used: {error}.", folder.display());
                cx.update(|cx| failure::say(why, cx));
                return None;
            }
            let copy = rex.download(&place.session, &[&path], &folder);
            let title = format!("Downloading {}", name_of(&path));
            let control = copy.control();
            cx.update(|cx| copies::follow(title, Some(place.block), control, cx));
            match copy.await {
                Ok(copied) => copied.paths.into_iter().next(),
                Err(Error::Cancelled) => None,
                Err(error) => {
                    cx.update(|cx| failure::tell_copy("Not Downloaded", &error, cx));
                    None
                }
            }
        }
    }

    /// Copies a file or a folder into the folder for downloads, and says where it is.
    pub fn download(&mut self, place: &Place, path: String, cx: &mut Context<Self>) {
        let bring = self.bring(place, &path, self.folder_for(place, cx), cx);
        cx.spawn(async move |_, cx| {
            let Some(copy) = bring(cx).await else {
                return;
            };
            let name = name_of(&copy.to_string_lossy());
            let show = move |_: &mut gpui::Window, cx: &mut App| cx.reveal_path(&copy);
            let notice = Notice::new(NoticeKind::Done, format!("Downloaded {name}"));
            cx.update(|cx| crate::shell::notify(notice.button("Show", show), cx));
        })
        .detach();
    }

    /// Copies a file to open it here. The copy of the last time makes room for the new one, but
    /// not when the user has changed it.
    pub(super) fn bring_to_open(
        &mut self,
        place: &Place,
        path: &Path,
        open: impl FnOnce(PathBuf, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let folder = self.folder_for(place, cx);
        let key = (folder.clone(), path.to_owned());
        let old = cx.default_global::<Opened>().0.get(&key).cloned();
        let bring = self.bring(place, &path.to_string_lossy(), folder, cx);
        cx.spawn(async move |_, cx| {
            let Some(new) = bring(cx).await else {
                return;
            };
            let replaced = cx.background_spawn(async move { Copy::new(replace(old, new)) });
            let copy = replaced.await;
            cx.update(|cx| {
                cx.default_global::<Opened>().0.insert(key, copy.clone());
                open(copy.path, cx);
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_copy_that_was_changed_is_never_replaced() {
        let folder = std::env::temp_dir().join(format!("dinorex-copies-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = |name: &str, text: &str| {
            let path = folder.join(name);
            std::fs::write(&path, text).unwrap();
            path
        };
        let old = Copy::new(file("a.txt", "one"));
        let path = replace(Some(old), file("a 2.txt", "two"));
        assert_eq!(path, folder.join("a.txt"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two");

        let old = Copy::new(path);
        let changed = std::fs::File::options().write(true).open(&old.path);
        let later = SystemTime::now() + Duration::from_secs(5);
        changed.unwrap().set_modified(later).unwrap();
        let path = replace(Some(old), file("a 2.txt", "three"));
        assert_eq!(path, folder.join("a 2.txt"));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
