//! Files dragged out of a file browser, to another pane or to another program.
//!
//! The desktop carries paths of this computer. What is on another machine is copied first, and the
//! drag starts once the copy is there.

use super::{Place, Places, copies, name_of};
use crate::failure;
use crate::workspace::Workspace;
use dinorex_term_view::shell_word;
use dinorex_ui::{Notice, NoticeKind};
use gpui::{
    App, AppContext, ClipboardEntry, ClipboardItem, Context, FileDragPaths, Global, Window,
};
use rex_client::{DragItem, Error, TERMINAL_CREATOR};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// How long a copy is good for the same drag again.
const FRESH: Duration = Duration::from_secs(300);

/// Where the copies made for drags come from.
#[derive(Default)]
pub struct Origins {
    copies: HashMap<PathBuf, Origin>,
    count: usize,
}

struct Origin {
    /// The machine of the block.
    host: Option<String>,
    path: String,
    at: Instant,
}

impl Global for Origins {}

pub fn init(cx: &mut App) {
    cx.set_global(Origins::default());
    // The ones of the last run. There is one app at a time.
    let old = cx.global::<Places>().drags.clone();
    cx.background_spawn(async move { drop(std::fs::remove_dir_all(old)) })
        .detach();
}

impl Origins {
    fn fresh_copy(&self, host: &Option<String>, path: &str) -> Option<PathBuf> {
        let mut copies = self.copies.iter();
        let copy = copies.find(|(copy, origin)| {
            let is_same = origin.host == *host && origin.path == path;
            is_same && origin.at.elapsed() < FRESH && copy.exists()
        });
        copy.map(|(copy, _)| copy.clone())
    }

    /// The paths on their own machine, when all of them come from this one.
    fn on_machine(&self, host: &Option<String>, paths: &[PathBuf]) -> Option<Vec<String>> {
        let origin = |path: &PathBuf| {
            let origin = self.copies.get(path)?;
            (origin.host == *host).then(|| origin.path.clone())
        };
        paths.iter().map(origin).collect()
    }
}

impl Workspace {
    /// The pointer has left the block with these.
    pub fn drag_out(
        &mut self,
        place: Place,
        items: Vec<DragItem>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if place.is_here(self, cx) {
            let path = |item: &DragItem| Some((item.path.clone()?.into(), is_folder(item)));
            let paths: Vec<(PathBuf, bool)> = items.iter().filter_map(path).collect();
            return start(paths, window);
        }
        let host = self.host_of(&place, cx);
        let origins = cx.global::<Origins>();
        let copy = |item: &DragItem| {
            let copy = origins.fresh_copy(&host, item.path.as_deref()?)?;
            Some((copy, is_folder(item)))
        };
        let known: Option<Vec<_>> = items.iter().map(copy).collect();
        match known {
            Some(paths) => start(paths, window),
            None => self.bring_to_drag(place, items, window, cx),
        }
    }

    fn host_of(&self, place: &Place, cx: &App) -> Option<String> {
        let session = self.find(&place.session, cx)?;
        session.block(&place.block)?.host_id.clone()
    }

    fn bring_to_drag(
        &mut self,
        place: Place,
        items: Vec<DragItem>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rex = self.core().read(cx).rex().clone();
        let host = self.host_of(&place, cx);
        let origins = cx.global_mut::<Origins>();
        origins.count += 1;
        let count = origins.count.to_string();
        let folder = cx.global::<Places>().drags.join(count);
        cx.spawn_in(window, async move |workspace, cx| {
            let made = {
                let folder = folder.clone();
                cx.background_spawn(async move { std::fs::create_dir_all(folder) })
            };
            if let Err(error) = made.await {
                let why = format!("A copy for the drag cannot be made: {error}.");
                let _ = cx.update(|_, cx| failure::say(why, cx));
                return;
            }
            let mut paths = Vec::new();
            for item in items {
                let copy = rex.download_dragged(&place.session, &place.block, &item, &folder);
                let name = name_of(item.name.as_deref().unwrap_or("a File"));
                let (block, control) = (place.block.clone(), copy.control());
                let title = format!("Copying {name}");
                let _ = cx.update(|_, cx| copies::follow(title, Some(block), control, cx));
                let copied = match copy.await {
                    Ok(copied) => copied.paths,
                    Err(Error::Cancelled) => return,
                    Err(error) => {
                        let _ = cx.update(|_, cx| failure::tell_copy("Not Copied", &error, cx));
                        return;
                    }
                };
                let is_folder = is_folder(&item);
                for copy in copied {
                    let origin = Origin {
                        host: host.clone(),
                        path: item.path.clone().unwrap_or_default(),
                        at: Instant::now(),
                    };
                    let known = copy.clone();
                    let _ = cx.update(|_, cx| {
                        cx.global_mut::<Origins>().copies.insert(known, origin);
                    });
                    paths.push((copy, is_folder));
                }
            }
            // It fails only when the window has closed.
            let _ = workspace.update_in(cx, |workspace, window, cx| {
                let terminal = place.terminal(workspace, cx);
                match terminal.is_some_and(|terminal| terminal.read(cx).is_held()) {
                    true => start(paths, window),
                    false => tell_ready(&paths, cx),
                }
            });
        })
        .detach();
    }
}

fn is_folder(item: &DragItem) -> bool {
    item.kind == "directory"
}

fn start(paths: Vec<(PathBuf, bool)>, window: &Window) {
    if !window.start_file_drag(FileDragPaths::new(paths)) {
        eprintln!("dinorex: the desktop does not take the drag");
    }
}

/// The button was released before the end of the copy.
fn tell_ready(paths: &[(PathBuf, bool)], cx: &mut App) {
    let what = match paths {
        [(path, _)] => name_of(&path.to_string_lossy()).to_string(),
        paths => format!("{} Files", paths.len()),
    };
    let notice = Notice::new(NoticeKind::Done, format!("{what} Can Be Dragged Now"));
    crate::shell::notify(notice.detail("The copy is here. Drag it again."), cx);
}

impl Workspace {
    /// What a pane gets from this drop. A file that comes from its own machine is not copied back
    /// there: its path is enough for a terminal.
    pub fn item_for(&self, place: &Place, item: ClipboardItem, cx: &App) -> ClipboardItem {
        let [ClipboardEntry::ExternalPaths(files)] = &item.entries[..] else {
            return item;
        };
        let session = self.find(&place.session, cx);
        let block = session
            .as_ref()
            .and_then(|session| session.block(&place.block));
        let Some(block) = block.filter(|block| block.creator == TERMINAL_CREATOR) else {
            return item;
        };
        match cx
            .global::<Origins>()
            .on_machine(&block.host_id, files.paths())
        {
            Some(paths) => {
                let words: Vec<_> = paths.iter().map(|path| shell_word(path)).collect();
                ClipboardItem::new_string(words.join(" "))
            }
            None => item,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_knows_where_it_comes_from() {
        let (here, there) = (Some("here".to_owned()), Some("there".to_owned()));
        let copy = PathBuf::from("/cache/1/a.txt");
        let mut origins = Origins::default();
        let origin = Origin {
            host: there.clone(),
            path: "/srv/a.txt".into(),
            at: Instant::now(),
        };
        origins.copies.insert(copy.clone(), origin);
        let paths = [copy.clone()];
        assert_eq!(
            origins.on_machine(&there, &paths),
            Some(vec!["/srv/a.txt".to_owned()])
        );
        assert_eq!(origins.on_machine(&here, &paths), None);
        assert_eq!(origins.on_machine(&there, &[copy, "/other".into()]), None);
        // The copy itself is gone.
        assert_eq!(origins.fresh_copy(&there, "/srv/a.txt"), None);
    }
}
