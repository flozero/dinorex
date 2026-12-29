//! Go to Directory: opens a tab in a folder of the machine where the pane is.

use super::listing::{HIDDEN, Listing, checked, is_deceptive};
use super::{Choice, Content, Then};
use crate::workspace::Workspace;
use dinorex_term_view::shell_word;
use dinorex_ui::Icon;
use dinorex_ui::picker::{Item, Page, Section};
use gpui::{App, AppContext, ClipboardItem, Context, Entity, Window};

pub struct GoToFolder {
    listing: Entity<Listing>,
}

impl GoToFolder {
    /// Starts in the folder of the current pane.
    pub fn new(
        workspace: &Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Option<Self> {
        let (session, block) = workspace.current_pane(cx)?;
        let core = workspace.core();
        let listing = cx.new(|cx| Listing::new(core, session, block, false, "", cx));
        workspace.follow_page(&listing, window, cx);
        Some(Self { listing })
    }
}

impl Content for GoToFolder {
    fn page(&self, _: &Workspace, cx: &App) -> Page {
        let listing = self.listing.read(cx);
        let typed = listing.typed();
        let mut items = Vec::new();
        if let Some(folder) = listing.folder() {
            let is_in_deceptive = listing.is_in_deceptive();
            if typed.name.is_empty() {
                let title = listing.short(folder);
                let item = Item::new(folder.to_owned(), title).icon(Icon::Folder);
                items.push(checked(item, is_in_deceptive));
            }
            for entry in listing.found() {
                let path = match folder.ends_with('/') {
                    true => format!("{folder}{}", entry.name),
                    false => format!("{folder}/{}", entry.name),
                };
                let item = Item::new(path, entry.name.clone())
                    .icon(Icon::Folder)
                    .completion(format!("{}{}/", typed.folder, entry.name));
                items.push(checked(item, is_in_deceptive || is_deceptive(&entry.name)));
            }
        }
        let mut page = Page::new("folder", "Folder…", vec![Section::new(items)])
            .titled("Go to")
            .action("copy", "Copy Path", "alt-enter")
            .enter("Open in New Tab");
        page.searched = true;
        page.loading = listing.is_loading();
        page.empty = Some(listing.problem().into());
        page
    }

    fn typed(&mut self, text: &str, _: &mut Workspace, cx: &mut Context<Workspace>) {
        self.listing
            .update(cx, |listing, cx| listing.look(text, cx));
    }

    fn choose(&mut self, choice: Choice, _: &mut Workspace, cx: &mut Context<Workspace>) -> Then {
        match choice {
            Choice::Item(path) => {
                Then::act(move |w, _, cx| w.open_folder(path.to_string().into(), cx))
            }
            Choice::Action { item: path, .. } if is_deceptive(&path) => Then::Refuse(HIDDEN.into()),
            Choice::Action { item: path, .. } => {
                cx.write_to_clipboard(ClipboardItem::new_string(shell_word(&path)));
                Then::close()
            }
            Choice::Items(_) | Choice::Text(_) => Then::Stay,
        }
    }
}
