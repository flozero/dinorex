//! Files between this computer and the machine of a pane, which can be the same one.
//!
//! - `copies.rs`: the copies on their way, how far they are, and how to stop them.
//! - `bring.rs`: from the server to this computer.
//! - `send.rs`: from this computer to a folder of the server.
//! - `drag.rs`: out of a file browser. `drag_cache.rs`: the copies that this leaves.
//! - `page.rs`: Open File, and Download File.

mod bring;
mod copies;
mod drag;
mod drag_cache;
mod page;
mod places;
mod send;
mod transfers;

pub use copies::{follow, shared as copies, show_transfers, size};
pub use page::{FilePage, Purpose};
pub use places::Places;
pub use send::{as_item, choose, title, upload};
use transfers::Transfers;

use crate::actions::Args;
use crate::core::kinds;
use crate::failure;
use crate::workspace::Workspace;
use dinorex_term_view::{Target, TerminalView};
use gpui::{App, Context, Entity, SharedString, Window};
use rex_client::{BlockId, Direction, DragItem, SessionId};
use serde::Deserialize;
use serde_json::json;
use std::path::{Path, PathBuf};

pub fn init(places: Places, cx: &mut App) {
    cx.set_global(places);
    copies::init(cx);
    drag::init(cx);
}

/// Where a file is: the machine of this block.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub session: SessionId,
    pub block: BlockId,
}

impl Place {
    pub fn current(w: &Workspace, cx: &App) -> Option<Self> {
        let (session, block) = w.current_pane(cx)?;
        Some(Self { session, block })
    }

    /// Whether its files are the ones of this computer.
    pub fn is_here(&self, w: &Workspace, cx: &App) -> bool {
        let rex = w.core().read(cx).rex();
        rex.shares_files_with(&self.session, &self.block)
    }

    fn terminal(&self, w: &Workspace, cx: &App) -> Option<Entity<TerminalView>> {
        w.terminal_of(&self.session, &self.block, cx)
    }
}

/// The last part of a path, for people.
pub fn name_of(path: &str) -> SharedString {
    let name = path.trim_end_matches('/').rsplit('/').next();
    let name = name.filter(|name| !name.is_empty()).unwrap_or(path);
    // A name can hold anything: nothing of it may start a line.
    name.replace(char::is_control, " ").into()
}

/// What the file browser has under its cursor.
pub fn selected(
    w: &Workspace,
    place: &Place,
    cx: &App,
) -> impl Future<Output = Option<DragItem>> + use<> {
    #[derive(Deserialize)]
    struct Selected {
        #[serde(default)]
        items: Vec<DragItem>,
    }
    let rex = w.core().read(cx).rex();
    let answer = rex.call_block(&place.session, &place.block, "selected", json!({}));
    async move {
        let selected: Selected = serde_json::from_value(answer.await.ok()?).ok()?;
        selected.items.into_iter().next()
    }
}

/// Whether the current pane is a file browser.
pub fn is_browser(w: &Workspace, cx: &App) -> bool {
    let block = w.current_block(cx);
    block.is_some_and(|block| block.flavor == kinds::BROWSER)
}

/// Files that are here already have nowhere to go.
pub fn same_computer(_: &Args, w: &Workspace, cx: &App) -> Option<&'static str> {
    let is_here = Place::current(w, cx)?.is_here(w, cx);
    is_here.then_some("The files of this pane are on this computer already.")
}

pub fn nothing_moves(_: &Args, _: &Workspace, cx: &App) -> Option<&'static str> {
    let is_empty = copies(cx).read(cx).running().is_empty();
    is_empty.then_some("No file is being copied.")
}

pub fn open(w: &mut Workspace, _: &Args, window: &mut Window, cx: &mut Context<Workspace>) {
    if let Some(page) = FilePage::new(w, Purpose::Open, window, cx) {
        w.toggle_page(page, None, window, cx);
    }
}

pub fn download(w: &mut Workspace, _: &Args, window: &mut Window, cx: &mut Context<Workspace>) {
    if !is_browser(w, cx) {
        if let Some(page) = FilePage::new(w, Purpose::Download, window, cx) {
            w.toggle_page(page, None, window, cx);
        }
        return;
    }
    let Some(place) = Place::current(w, cx) else {
        return;
    };
    let selected = selected(w, &place, cx);
    cx.spawn(async move |workspace, cx| {
        let path = selected.await.and_then(|item| item.path);
        // It fails only when the window has closed.
        let _ = workspace.update(cx, |workspace, cx| match path {
            Some(path) => workspace.download(&place, path, cx),
            None => failure::say("Nothing is selected.", cx),
        });
    })
    .detach();
}

/// The file of the link that the menu is about.
fn menu_file(w: &Workspace, cx: &App) -> Option<(Place, String)> {
    let terminal = w.terminal(cx)?;
    let Target::File { path, .. } = terminal.read(cx).menu_link()? else {
        return None;
    };
    Some((Place::current(w, cx)?, path.to_str()?.to_owned()))
}

pub fn link_in_pane(w: &mut Workspace, cx: &mut Context<Workspace>) {
    if let Some((place, path)) = menu_file(w, cx) {
        w.open_in_pane(&place, &path, cx);
    }
}

pub fn download_link(w: &mut Workspace, cx: &mut Context<Workspace>) {
    if let Some((place, path)) = menu_file(w, cx) {
        w.download(&place, path, cx);
    }
}

impl Workspace {
    /// Opens a file or a folder of the machine of this block in a pane beside it. The server says
    /// which type of block shows it.
    pub fn open_in_pane(&mut self, place: &Place, path: &str, cx: &mut Context<Self>) {
        let toward = self.best_side_of(&place.session, &place.block, cx);
        let (direction, _) = crate::workspace::side(toward);
        let direction = match direction {
            Direction::Horizontal => "horizontal",
            Direction::Vertical => "vertical",
        };
        let args = json!({
            "session_id": place.session, "opener": place.block, "direction": direction,
            "items": [{"kind": "file", "path": path}],
        });
        let answer = self.core().read(cx).rex().call("session.open_items", args);
        cx.spawn(async move |_, cx| {
            if let Err(error) = answer.await {
                cx.update(|cx| failure::tell(&error, cx));
            }
        })
        .detach();
    }

    /// Opens a file with the app that the desktop has for it. A copy comes first when it is on
    /// another machine.
    pub fn open_in_app(&mut self, place: &Place, path: &Path, cx: &mut Context<Self>) {
        let Some(terminal) = place.terminal(self, cx) else {
            return;
        };
        let open = move |path: PathBuf, cx: &mut App| {
            terminal.update(cx, |terminal, cx| terminal.open_file(path, cx))
        };
        match place.is_here(self, cx) {
            true => open(path.to_owned(), cx),
            false => self.bring_to_open(place, path, open, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_has_a_name_for_people() {
        assert_eq!(name_of("/a/b c.txt"), "b c.txt");
        assert_eq!(name_of("/a/b/"), "b");
        assert_eq!(name_of("/"), "/");
        assert_eq!(name_of("/a\nb"), "a b");
    }
}
