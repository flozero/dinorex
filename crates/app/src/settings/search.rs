//! The settings found on every page.

use super::page::{CHANGED, is_shown, place_title};
use super::screen::Screen;
use dinorex_ui::controls::{card, card_section, setting_row};
use dinorex_ui::settings::list::{self, Page, Setting};
use dinorex_ui::{Settings, TextRole, Theme, Typography};
use gpui::{AnyElement, App, Context, IntoElement, Styled, Window, div, prelude::*, px};

/// The pages that are more than their settings, and the words that find them.
const PAGES: [(Page, &str); 4] = [
    (
        Page::Server,
        "server restart version logs uptime socket diagnostics debug",
    ),
    (
        Page::Shortcuts,
        "shortcuts keys keyboard bindings init.lua conflicts",
    ),
    (
        Page::Themes,
        "themes import ghostty iterm colors edit folder",
    ),
    (
        Page::General,
        "general version settings.json reset about dinorex",
    ),
];

fn is_found(setting: &Setting, search: &str, cx: &App) -> bool {
    let is_found = match search == CHANGED {
        true => setting.is_ready() && setting.is_changed(Settings::get(cx)),
        false => setting.matches(search),
    };
    is_found && is_shown(setting, cx)
}

fn pages(search: &str) -> impl Iterator<Item = Page> {
    let search = search.to_lowercase();
    let found = PAGES.into_iter().filter(move |(_, words)| {
        search
            .split_whitespace()
            .all(|searched| words.split(' ').any(|word| word.starts_with(searched)))
    });
    found.map(|(page, _)| page)
}

impl Screen {
    /// Every setting that has the words, under its page and its section.
    pub(super) fn found(
        &mut self,
        search: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut cards = Vec::new();
        for section in list::sections() {
            let settings = section.settings.iter();
            let found = settings.filter(|setting| is_found(setting, search, cx));
            let found: Vec<_> = found.collect();
            let rows: Vec<_> = found
                .into_iter()
                .map(|setting| self.row(setting, search, window, cx))
                .collect();
            if !rows.is_empty() {
                let title = place_title(section, search, cx);
                cards.push(card_section(title, card().children(rows)).into_any_element());
            }
        }
        let pages = pages(search).map(|page| {
            setting_row(page.title())
                .search(search.to_owned())
                .on_open(cx.listener(move |this, _, window, cx| this.go(page.into(), window, cx)))
        });
        let pages: Vec<_> = pages.collect();
        if !pages.is_empty() {
            cards.push(card_section("Pages", card().children(pages)).into_any_element());
        }
        if cards.is_empty() {
            let text = format!("Nothing has \"{search}\".");
            let quiet = Theme::get(cx).surfaces.text_secondary;
            let nothing = div()
                .pt(px(80.))
                .text_center()
                .text_role(TextRole::Row)
                .text_color(quiet)
                .child(text);
            cards.push(nothing.into_any_element());
        }
        cards
    }

    /// Goes to the next setting that was found, around the end.
    pub(super) fn next_result(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let search = self.searched(cx);
        let found = list::settings().filter(|setting| is_found(setting, &search, cx));
        let found: Vec<_> = found.collect();
        if found.is_empty() {
            if let Some(page) = pages(&search).next() {
                self.go(page.into(), window, cx);
            }
            return;
        }
        let count = found.len();
        let next = match (self.result, forward) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(now), true) => (now + 1) % count,
            (Some(now), false) => (now + count - 1) % count,
        };
        self.result = Some(next);
        self.mark(found[next].name, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_found_by_what_is_on_it() {
        let found = |search: &str| pages(search).collect::<Vec<_>>();
        assert_eq!(found("restart"), [Page::Server]);
        assert_eq!(found("import gho"), [Page::Themes]);
        assert_eq!(found("version"), [Page::Server, Page::General]);
        assert_eq!(found("import restart"), []);
    }
}
