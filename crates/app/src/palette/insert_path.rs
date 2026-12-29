//! Insert Path: a small list beside the cursor of the terminal, that writes a path there.

use super::listing::{Listing, checked, is_deceptive};
use super::{Choice, Content, Place, Then, recent_paths};
use crate::actions::Args;
use crate::workspace::Workspace;
use dinorex_term_view::TerminalView;
use dinorex_ui::Icon;
use dinorex_ui::picker::{Item, Kind, Page, Section};
use gpui::{App, AppContext, Context, Entity, SharedString, Window};

const RECENT: &str = "recent:";
const PATH: &str = "path:";

pub struct InsertPath {
    terminal: Entity<TerminalView>,
    listing: Entity<Listing>,
    /// What the user had typed in the terminal already.
    started: String,
    typed: String,
}

impl InsertPath {
    /// Opens the list at the cursor of the current pane.
    pub fn open(
        workspace: &mut Workspace,
        _: &Args,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let place = workspace.current_pane(cx).zip(workspace.terminal(cx));
        let Some(((session, block), terminal)) = place else {
            return;
        };
        let started = terminal.read(cx).started_path();
        let cursor = terminal.read(cx).cursor_bounds();
        let core = workspace.core();
        let listing = cx.new(|cx| Listing::new(core, session, block, true, &started, cx));
        workspace.follow_page(&listing, window, cx);
        let content = Self {
            terminal,
            listing,
            typed: started.clone(),
            started,
        };
        let place = cursor.map_or(Place::default(), Place::Cursor);
        workspace.open_content(Box::new(content), place, window, cx);
    }

    fn recent(&self, listing: &Listing, cx: &App) -> Vec<Item> {
        let typed = self.typed.to_lowercase();
        let recent = recent_paths::get(cx).iter();
        let item = |path: &String| {
            let title = listing.short(path);
            let is_wanted = title.to_lowercase().contains(&typed);
            let item = || Item::new(format!("{RECENT}{path}"), title).icon(Icon::Clock);
            is_wanted.then(|| checked(item(), is_deceptive(path)))
        };
        recent.filter_map(item).collect()
    }
}

impl Content for InsertPath {
    fn page(&self, _: &Workspace, cx: &App) -> Page {
        let listing = self.listing.read(cx);
        let typed = listing.typed();
        let mut items = Vec::new();
        if let Some(whole) = listing.folder() {
            let is_in_deceptive = listing.is_in_deceptive();
            if typed.name.is_empty() && !typed.folder.is_empty() {
                let folder = typed.folder.clone();
                let title = listing.short(whole);
                let item = Item::new(format!("{PATH}{folder}"), title).icon(Icon::Folder);
                items.push(checked(item, is_in_deceptive));
            }
            for entry in listing.found() {
                let path = format!("{}{}", typed.folder, entry.name);
                let (icon, end) = match entry.file {
                    true => (Icon::Document, ""),
                    false => (Icon::Folder, "/"),
                };
                let item = Item::new(format!("{PATH}{path}"), entry.name.clone())
                    .icon(icon)
                    .completion(format!("{path}{end}"));
                items.push(checked(item, is_in_deceptive || is_deceptive(&entry.name)));
            }
        }
        let recent = self.recent(listing, cx);
        let sections = match recent.is_empty() {
            true => vec![Section::new(items)],
            false => vec![Section::new(recent), Section::after_line(items)],
        };
        let mut page = Page::new("insert-path", "Path…", sections)
            .action("forget", "Forget", "shift-delete")
            .enter("Insert");
        page.text = self.started.clone().into();
        page.searched = true;
        page.loading = listing.is_loading();
        page.empty = Some(listing.problem().into());
        page
    }

    fn kind(&self) -> Kind {
        Kind::Popup
    }

    fn typed(&mut self, text: &str, _: &mut Workspace, cx: &mut Context<Workspace>) {
        self.typed = text.to_owned();
        self.listing
            .update(cx, |listing, cx| listing.look(text, cx));
    }

    fn choose(&mut self, choice: Choice, _: &mut Workspace, cx: &mut Context<Workspace>) -> Then {
        match choice {
            Choice::Item(item) => {
                let listing = self.listing.read(cx);
                let (written, whole) = match item.strip_prefix(RECENT) {
                    Some(path) => (listing.short(path), path.to_owned()),
                    None => {
                        let path = item.strip_prefix(PATH).unwrap_or(&item);
                        (path.to_owned(), whole_path(listing, path))
                    }
                };
                recent_paths::add(whole, cx);
                let (terminal, started) = (self.terminal.clone(), self.started.clone());
                Then::act(move |_, window, cx| {
                    terminal.update(cx, |terminal, cx| {
                        terminal.insert_path(&started, &written, window, cx)
                    });
                })
            }
            Choice::Action { item, .. } => {
                if let Some(path) = item.strip_prefix(RECENT) {
                    recent_paths::forget(path, cx);
                }
                Then::Stay
            }
            Choice::Items(_) | Choice::Text(_) => Then::Stay,
        }
    }
}

/// The path from the root, to use it again from another folder.
fn whole_path(listing: &Listing, path: &str) -> String {
    let folder = listing.folder().unwrap_or_default();
    let name: SharedString = match path.rsplit_once('/') {
        Some((_, name)) => name.to_owned().into(),
        None => path.to_owned().into(),
    };
    match (&*name, folder.ends_with('/')) {
        ("", _) => folder.to_owned(),
        (name, true) => format!("{folder}{name}"),
        (name, false) => format!("{folder}/{name}"),
    }
}
