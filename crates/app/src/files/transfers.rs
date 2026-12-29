//! Transfers: the copies on their way, to stop one of them.

use super::copies;
use crate::palette::{Choice, Content, Then};
use crate::workspace::Workspace;
use dinorex_ui::Icon;
use dinorex_ui::picker::{Item, Page, Section};
use gpui::{App, Context, Window};

pub struct Transfers;

impl Transfers {
    pub fn new(w: &Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let copies = copies::shared(cx).clone();
        w.follow_page(&copies, window, cx);
        Self
    }
}

impl Content for Transfers {
    fn page(&self, _: &Workspace, cx: &App) -> Page {
        let running = copies::shared(cx).read(cx).running().iter();
        let items = running.map(|copy| {
            let far = copy.percent().map(|percent| format!("{percent} %"));
            Item::new(copy.id.to_string(), copy.title.clone())
                .icon(Icon::Document)
                .detail(far.unwrap_or_else(|| "Starting…".to_owned()))
        });
        let mut page = Page::new(
            "transfers",
            "Search copies…",
            vec![Section::new(items.collect())],
        )
        .titled("Transfers")
        .enter("Cancel This Copy");
        page.empty = Some("Every copy has ended.".into());
        page
    }

    fn choose(&mut self, choice: Choice, _: &mut Workspace, cx: &mut Context<Workspace>) -> Then {
        if let Choice::Item(id) = choice
            && let Ok(id) = id.parse()
        {
            copies::shared(cx).read(cx).cancel(id);
        }
        Then::Stay
    }
}
