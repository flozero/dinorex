//! Files dragged out of a file browser, to another pane or to another program.
//!
//! The desktop carries paths of this computer. What is on another machine is copied first, and the
//! drag starts once the copy is there.

use super::{Place, Places, copies, drag_cache, name_of};
use crate::failure;
use crate::workspace::Workspace;
use dinorex_term_view::shell_word;
use dinorex_ui::{Notice, NoticeKind};
use gpui::{
    App, AppContext, AsyncWindowContext, ClipboardEntry, ClipboardItem, Context, FileDragPaths,
    Global, WeakEntity, Window,
};
use rex_client::{DragItem, Error, Rex, TERMINAL_CREATOR};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The user has this long to drag again what was not there in time.
const FRESH: Duration = Duration::from_secs(60);

/// What is dragged, and whether each is a folder.
type Files = Vec<(PathBuf, bool)>;

/// Where the copies made for drags come from.
#[derive(Default)]
pub struct Origins {
    copies: HashMap<PathBuf, Origin>,
    ready: Option<Ready>,
}

struct Origin {
    /// The machine of the block.
    host: Option<String>,
    path: String,
}

/// Copies that came after the button was released. They are for the next drag only: the files can
/// change on the server, which gives no date of them.
struct Ready {
    host: Option<String>,
    items: Vec<DragItem>,
    files: Files,
    at: Instant,
}

impl Global for Origins {}

pub fn init(cx: &mut App) {
    cx.set_global(Origins::default());
    let drags = cx.global::<Places>().drags.clone();
    cx.background_spawn(async move { drag_cache::clean(&drags) })
        .detach();
}

impl Origins {
    fn take_ready(&mut self, host: &Option<String>, items: &[DragItem]) -> Option<Files> {
        let ready = self.ready.take()?;
        let is_same = |(one, other): (&DragItem, &DragItem)| {
            one.path.is_some() && one.path == other.path && one.size == other.size
        };
        let are_same =
            ready.items.len() == items.len() && ready.items.iter().zip(items).all(is_same);
        (ready.host == *host && are_same && ready.at.elapsed() < FRESH).then_some(ready.files)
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
            return start(items.iter().filter_map(path).collect(), window);
        }
        let host = self.host_of(&place, cx);
        match cx.global_mut::<Origins>().take_ready(&host, &items) {
            Some(files) => start(files, window),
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
        let folder = drag_cache::new_folder(&cx.global::<Places>().drags);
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
            let copied = copy_all(&rex, &place, &items, &folder, &workspace, cx).await;
            let is_whole = copied.is_some();
            let kept = cx.background_spawn(async move {
                match is_whole {
                    true => drag_cache::mark_whole(&folder),
                    // Nobody has seen the ones that came.
                    false => std::fs::remove_dir_all(&folder),
                }
            });
            if let Err(error) = kept.await {
                eprintln!("dinorex: the folder of a drag: {error}");
            }
            let Some(copied) = copied else { return };
            // It fails only when the window has closed.
            let _ = workspace.update_in(cx, |workspace, window, cx| {
                let origins = cx.global_mut::<Origins>();
                for (item, copy) in &copied {
                    let path = item.path.clone().unwrap_or_default();
                    let host = host.clone();
                    origins.copies.insert(copy.clone(), Origin { host, path });
                }
                let files = copied.into_iter();
                let files: Files = files.map(|(item, copy)| (copy, is_folder(item))).collect();
                let terminal = place.terminal(workspace, cx);
                if terminal.is_some_and(|terminal| terminal.read(cx).is_held()) {
                    return start(files, window);
                }
                tell_ready(&files, cx);
                cx.global_mut::<Origins>().ready = Some(Ready {
                    host,
                    items: items.clone(),
                    files,
                    at: Instant::now(),
                });
            });
        })
        .detach();
    }
}

/// Copies these one after the other. `None` when one of them did not come, or when the window has
/// closed: the drag is over then.
async fn copy_all<'a>(
    rex: &Rex,
    place: &Place,
    items: &'a [DragItem],
    folder: &Path,
    workspace: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> Option<Vec<(&'a DragItem, PathBuf)>> {
    let mut all = Vec::new();
    for item in items {
        let copy = rex.download_dragged(&place.session, &place.block, item, folder);
        let control = copy.control();
        let title = format!(
            "Copying {}",
            name_of(item.name.as_deref().unwrap_or("a File"))
        );
        let followed = workspace.update_in(cx, |_, _, cx| {
            copies::follow(title, Some(place.block.clone()), control.clone(), cx);
            let control = control.clone();
            cx.on_release(move |_, _| control.cancel())
        });
        let Ok(_until_copied) = followed else {
            control.cancel();
            return None;
        };
        match copy.await {
            Ok(copied) => all.extend(copied.paths.into_iter().map(|copy| (item, copy))),
            Err(Error::Cancelled) => return None,
            Err(error) => {
                let _ = cx.update(|_, cx| failure::tell_copy("Not Copied", &error, cx));
                return None;
            }
        }
    }
    Some(all)
}

fn is_folder(item: &DragItem) -> bool {
    item.kind == "directory"
}

fn start(paths: Files, window: &Window) {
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
    use serde_json::json;

    #[test]
    fn a_copy_knows_where_it_comes_from() {
        let (here, there) = (Some("here".to_owned()), Some("there".to_owned()));
        let copy = PathBuf::from("/cache/1/a.txt");
        let mut origins = Origins::default();
        let origin = Origin {
            host: there.clone(),
            path: "/srv/a.txt".into(),
        };
        origins.copies.insert(copy.clone(), origin);
        let paths = [copy.clone()];
        assert_eq!(
            origins.on_machine(&there, &paths),
            Some(vec!["/srv/a.txt".to_owned()])
        );
        assert_eq!(origins.on_machine(&here, &paths), None);
        assert_eq!(origins.on_machine(&there, &[copy, "/other".into()]), None);
    }

    #[test]
    fn a_copy_that_waits_is_for_one_drag() {
        let there = Some("there".to_owned());
        let item = |path: &str, size: u64| {
            let item = json!({ "kind": "file", "path": path, "size": size });
            vec![serde_json::from_value::<DragItem>(item).unwrap()]
        };
        let files = vec![(PathBuf::from("/cache/1/a.txt"), false)];
        let mut origins = Origins::default();
        let mut take = |host: &Option<String>, items: &[DragItem]| {
            origins.ready.get_or_insert_with(|| Ready {
                host: there.clone(),
                items: item("/srv/a.txt", 3),
                files: files.clone(),
                at: Instant::now(),
            });
            let taken = origins.take_ready(host, items);
            assert!(origins.ready.is_none());
            taken
        };
        assert_eq!(take(&there, &item("/srv/a.txt", 3)), Some(files.clone()));
        assert_eq!(take(&there, &item("/srv/a.txt", 4)), None);
        assert_eq!(take(&there, &item("/srv/b.txt", 3)), None);
        assert_eq!(take(&None, &item("/srv/a.txt", 3)), None);
    }
}
