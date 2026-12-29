//! Open File and Download File: the files of the machine of the pane, by their path.

use super::Place;
use crate::palette::{Choice, Content, Listing, Then, is_deceptive};
use crate::workspace::Workspace;
use dinorex_ui::Icon;
use dinorex_ui::picker::{Item, Page, Section};
use gpui::{App, AppContext, Context, Entity, SharedString, Window};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Purpose {
    Open,
    Download,
}

pub struct FilePage {
    place: Place,
    listing: Entity<Listing>,
    purpose: Purpose,
}

const LOOK: &str = "look";
const APP: &str = "app";

impl FilePage {
    /// Starts in the folder of the current pane.
    pub fn new(
        w: &Workspace,
        purpose: Purpose,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Option<Self> {
        let place = Place::current(w, cx)?;
        let Place { session, block } = place.clone();
        let listing = cx.new(|cx| Listing::new(w.core(), session, block, true, "", cx));
        w.follow_page(&listing, window, cx);
        Some(Self {
            place,
            listing,
            purpose,
        })
    }
}

impl Content for FilePage {
    fn page(&self, _: &Workspace, cx: &App) -> Page {
        let listing = self.listing.read(cx);
        let typed = listing.typed();
        let mut items = Vec::new();
        if let Some(folder) = listing.folder() {
            if typed.name.is_empty() {
                let title = listing.short(folder);
                items.push(Item::new(folder.to_owned(), title).icon(Icon::Folder));
            }
            for entry in listing.found() {
                let path = format!("{}/{}", folder.trim_end_matches('/'), entry.name);
                let (icon, end) = match entry.file {
                    true => (Icon::Document, ""),
                    false => (Icon::Folder, "/"),
                };
                let item = Item::new(path, entry.name.clone())
                    .icon(icon)
                    .completion(format!("{}{}{end}", typed.folder, entry.name));
                items.push(match is_deceptive(&entry.name) {
                    true => item.disabled("Its name has hidden characters."),
                    false => item,
                });
            }
        }
        let sections = vec![Section::new(items)];
        let mut page = match self.purpose {
            Purpose::Open => Page::new("open-file", "Path…", sections)
                .titled("Open File")
                .action(LOOK, "Quick Look", "alt-enter")
                .action(APP, "Open in App", "ctrl-enter")
                .enter("Open in Pane"),
            Purpose::Download => Page::new("download-file", "Path…", sections)
                .titled("Download File")
                .enter("Download"),
        };
        page.searched = true;
        page.loading = listing.is_loading();
        page.empty = Some(listing.problem().into());
        page
    }

    fn typed(&mut self, text: &str, _: &mut Workspace, cx: &mut Context<Workspace>) {
        self.listing
            .update(cx, |listing, cx| listing.look(text, cx));
    }

    fn choose(&mut self, choice: Choice, _: &mut Workspace, _: &mut Context<Workspace>) -> Then {
        let (path, action): (SharedString, Option<SharedString>) = match choice {
            Choice::Item(path) => (path, None),
            Choice::Action { item, action } => (item, Some(action)),
            Choice::Items(_) | Choice::Text(_) => return Then::Stay,
        };
        let (place, purpose) = (self.place.clone(), self.purpose);
        Then::act(move |w, window, cx| match (purpose, action.as_deref()) {
            (Purpose::Download, _) => w.download(&place, path.to_string(), cx),
            (_, Some(LOOK)) => w.look_at_path(&place, path.to_string(), window, cx),
            (_, Some(_)) => w.open_in_app(&place, Path::new(&*path), cx),
            (_, None) => w.open_in_pane(&place, &path, cx),
        })
    }
}
