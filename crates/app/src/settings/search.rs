//! The settings found on every page.

use super::page::{CHANGED, is_shown, place_title};
use super::screen::Screen;
use dinorex_ui::controls::{card, card_section, setting_row};
use dinorex_ui::settings::list::{self, Page, Setting};
use dinorex_ui::{TextRole, Theme, Themes, Typography, can_reset};
use gpui::{AnyElement, App, Context, IntoElement, Styled, Window, div, prelude::*, px};

/// The pages that are more than their settings, and the words that find them.
const PAGES: [(Page, &str); 6] = [
    (
        Page::Integrations,
        "integrations coding agents ai claude code codex opencode pi antigravity skill hooks name sessions",
    ),
    (
        Page::Server,
        "server restart version logs uptime socket compatibility update debug",
    ),
    (
        Page::Diagnostics,
        "diagnostics gpu graphics card driver processor memory network requests api frames",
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
        true => setting.is_ready() && can_reset(setting, cx),
        false => setting.matches(search),
    };
    is_found && is_shown(setting, cx)
}

/// The page of the themes is found by the name of each theme too.
fn pages(search: &str, themes: &Themes) -> Vec<Page> {
    let search = search.to_lowercase();
    let has_theme = themes
        .iter()
        .any(|theme| theme.name.to_lowercase().contains(search.trim()));
    let mut found = Vec::new();
    for (page, words) in PAGES {
        let has_words = search
            .split_whitespace()
            .all(|searched| words.split(' ').any(|word| word.starts_with(searched)));
        if has_words || (page == Page::Themes && has_theme) {
            found.push(page);
        }
    }
    found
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
        let pages = pages(search, Themes::get(cx)).into_iter().map(|page| {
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
            if let Some(page) = pages(&search, Themes::get(cx)).first() {
                self.go((*page).into(), window, cx);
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
        let found = |search: &str| pages(search, &Themes::default());
        assert_eq!(found("restart"), [Page::Server]);
        assert_eq!(found("import gho"), [Page::Themes]);
        assert_eq!(found("catppuccin mo"), [Page::Themes]);
        assert_eq!(found("version"), [Page::Server, Page::General]);
        assert_eq!(found("import restart"), []);
    }
}
