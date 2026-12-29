//! New Block: every type of block that a pane can show.

use super::{Place, spec};
use crate::core::kinds;
use crate::palette::{Choice, Content, Then};
use crate::workspace::Workspace;
use dinorex_ui::picker::{Item, Page, Section};
use gpui::{App, Context};
use rex_client::{BlockType, Catalog};

const SPLIT: &str = "split";

pub struct NewBlock;

fn item(kind: &BlockType, catalog: &Catalog) -> Item {
    let title = kinds::type_title(kind);
    let item = Item::new(kind.flavor.clone(), title.clone())
        .program(kinds::tile(&kind.flavor, catalog))
        .keywords(format!("{} {}", kind.flavor, kind.description));
    let item = match &kind.plugin {
        Some(plugin) if **plugin != *title => item.detail(plugin.clone()),
        _ => item,
    };
    match &kind.unavailable {
        Some(why) if why.message.is_empty() => item.disabled("It cannot start now."),
        Some(why) => item.disabled(crate::failure::sentence(&why.message)),
        None => item,
    }
}

impl Content for NewBlock {
    fn page(&self, workspace: &Workspace, cx: &App) -> Page {
        let catalog = &workspace.core().read(cx).state().catalog;
        let types = catalog.types.iter().filter(|kind| kinds::has_window(kind));
        let (theirs, ours): (Vec<_>, Vec<_>) = types.partition(|kind| kind.plugin.is_some());
        let items = |types: Vec<&BlockType>| {
            let items = types.into_iter().map(|kind| item(kind, catalog));
            items.collect::<Vec<_>>()
        };
        let mut sections = vec![Section::new(items(ours))];
        if !theirs.is_empty() {
            sections.push(Section::titled("Plugins", items(theirs)));
        }
        Page::new("new-block", "Search block types…", sections)
            .titled("New Block")
            .action(SPLIT, "Open Beside", "alt-enter")
            .enter("Open in New Tab")
    }

    fn choose(
        &mut self,
        choice: Choice,
        workspace: &mut Workspace,
        cx: &mut Context<Workspace>,
    ) -> Then {
        let (flavor, place) = match choice {
            Choice::Item(flavor) => (flavor, Place::Tab),
            Choice::Action { item, .. } => (item, Place::BestSide),
            Choice::Items(_) | Choice::Text(_) => return Then::Stay,
        };
        let pane = workspace.current_pane(cx).map(|(_, pane)| pane);
        let spec = spec(&flavor, pane.as_ref(), workspace, cx);
        Then::act(move |w, _, cx| w.open_block(spec, place, cx))
    }
}
