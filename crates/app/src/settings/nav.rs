//! The list of pages.

use super::screen::Screen;
use dinorex_ui::Glyph;
use dinorex_ui::controls::nav_row;
use dinorex_ui::settings::list::Page;
use gpui::{
    Context, IntoElement, KeyDownEvent, ParentElement, Pixels, Styled, div, prelude::*, px,
};

/// The icon of a page, and the color of its tile.
fn look(page: Page) -> (Glyph, u32) {
    match page {
        Page::Server => (Glyph::Server, 0x3f7fd9),
        Page::Diagnostics => (Glyph::Chart, 0x3f7fd9),
        Page::General => (Glyph::Gear, 0x8a8f98),
        Page::RemoteHosts => (Glyph::Network, 0x3f7fd9),
        Page::Interface => (Glyph::Window, 0x3d6fe0),
        Page::Tabs => (Glyph::Tabs, 0x3d6fe0),
        Page::Panes => (Glyph::Panes, 0x3d6fe0),
        Page::Themes => (Glyph::Palette, 0x9a55d8),
        Page::Terminal => (Glyph::Terminal, 0x33363b),
        Page::Fonts => (Glyph::Type, 0x33363b),
        Page::Shortcuts => (Glyph::Keyboard, 0x6b7280),
        Page::Integrations => (Glyph::Blocks, 0x2f9e64),
        Page::Notifications => (Glyph::Bell, 0xd6453d),
        Page::QuickTerminal => (Glyph::Bolt, 0xe08a1e),
        Page::Developer => (Glyph::Hammer, 0x6b7280),
    }
}

/// The pages of the list: the others open from one of them.
pub fn pages() -> impl Iterator<Item = Page> {
    Page::all().filter(|page| page.is_ready() && page.parent().is_none())
}

/// The page after this one in the list, or before it. It stops at the ends.
pub fn beside(page: Page, forward: bool) -> Page {
    let page = page.parent().unwrap_or(page);
    let pages: Vec<_> = pages().collect();
    let index = pages.iter().position(|other| *other == page).unwrap_or(0);
    let next = match forward {
        true => (index + 1).min(pages.len() - 1),
        false => index.saturating_sub(1),
    };
    pages[next]
}

const RING: Pixels = px(3.);

impl Screen {
    /// `only_icons`: for a small window.
    pub(super) fn nav(&self, only_icons: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let page = self.page();
        let current = page.parent().unwrap_or(page);
        let is_searching = self.is_searching(cx);
        let server = match self.core.read(cx).state().is_connected() {
            true => "Running",
            false => "Not connected",
        };
        let mut groups = Vec::new();
        for group in Page::GROUPS {
            let pages = group.iter().copied();
            let pages = pages.filter(|page| page.is_ready() && page.parent().is_none());
            let rows = pages.map(|page| {
                let (icon, color) = look(page);
                let label = if only_icons { "" } else { page.title() };
                let about = (page == Page::Server && !only_icons).then_some(server);
                nav_row(page.title(), icon, color, label)
                    .about(about)
                    .tooltip(only_icons.then_some(page.title()))
                    .selected(page == current && !is_searching)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.go(page.into(), window, cx);
                    }))
            });
            let rows: Vec<_> = rows.collect();
            if !rows.is_empty() {
                groups.push(div().flex().flex_col().children(rows));
            }
        }
        div()
            .id("pages")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(13.))
            // Room for the ring around the row that has the focus.
            .m(-RING)
            .p(RING)
            .overflow_y_scroll()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let keys = &event.keystroke;
                if !keys.modifiers.modified() && ["up", "down"].contains(&keys.key.as_str()) {
                    this.walk(keys.key == "down", window, cx);
                    cx.stop_propagation();
                }
            }))
            .children(groups)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrows_go_through_the_list() {
        assert_eq!(beside(Page::Server, false), Page::Server);
        assert_eq!(beside(Page::Server, true), Page::General);
        // From a page that is not in the list, beside the one that opens it.
        assert_eq!(beside(Page::Tabs, true), Page::Themes);
        let last = pages().last().expect("a page");
        assert_eq!(beside(last, true), last);
    }
}
