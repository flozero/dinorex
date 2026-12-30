//! The cards of a page: its settings, and what some pages have around them.

use super::desktop_shortcuts::desktop_shortcuts;
use super::files;
use super::pickers::rows;
use super::pictures::{has_pictures, pictures};
use super::route::Route;
use super::screen::{Question, Screen, row_button};
use super::themes;
use dinorex_term_view::{missing_styles, sample};
use dinorex_ui::controls::{
    Card, SettingRow, button, card, card_section, marked_text, setting_row,
};
use dinorex_ui::settings::list::{self, Control, Page, Section, Setting};
use dinorex_ui::{
    Icon, PillKind, Settings, TextRole, Theme, Themes, Typography, can_reset, reset_setting,
    reset_settings, settings_file, settings_problem,
};
use gpui::{
    AnyElement, App, Context, IntoElement, ParentElement, SharedString, Styled, Window, div,
    prelude::*, px,
};
use std::path::PathBuf;
use std::rc::Rc;

/// It is there only for a font without some style.
const MADE_UP_STYLES: &str = "terminal.advanced_fonts.synthesize";

/// Finds the settings that are not as they come.
pub const CHANGED: &str = "@changed";

impl Screen {
    pub(super) fn cards(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let page = self.page();
        let mut cards = self.before(page, cx);
        for section in list::sections().filter(|section| section.page == page) {
            let settings = section.settings.iter();
            let shown: Vec<_> = settings.filter(|it| is_shown(it, cx)).collect();
            let rows: Vec<_> = shown
                .into_iter()
                .map(|setting| self.row(setting, "", window, cx))
                .collect();
            if rows.is_empty() {
                continue;
            }
            let more = section.more.filter(|page| page.is_ready());
            let more = more.map(|page| self.more(page, cx));
            let card = card().children(rows).children(more);
            cards.push(card_section(section.title, card).into_any_element());
        }
        cards.extend(self.after(page, cx));
        cards.extend(self.footer(page, cx));
        cards
    }

    /// The row of a setting, with the words of the search marked.
    pub(super) fn row(
        &mut self,
        setting: &'static Setting,
        search: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> SettingRow {
        // A result of the search stays on one line.
        let is_pictured = search.is_empty() && has_pictures(setting);
        let control = (!is_pictured).then(|| self.fields.control(setting, window, cx));
        let is_marked = self.marked == Some(setting.name);
        let mark = is_marked.then(|| self.marked_row.mark());
        let row = setting_row(setting.title)
            .about(about(setting, cx))
            .search(search.to_owned())
            .highlighted(is_marked)
            .control(div().children(mark).children(control));
        let workspace = self.workspace.clone();
        let row = row.on_menu(move |event, window, cx| {
            // It fails when the window has closed.
            let _ = workspace.update(cx, |workspace, cx| {
                workspace.open_setting_menu(setting.name, event.position, window, cx)
            });
        });
        let row = match setting.control {
            _ if is_pictured => row.below(pictures(setting, cx)),
            Control::Theme { dark } if search.is_empty() => {
                row.below(themes::gallery(setting, dark, &self.workspace, cx))
            }
            Control::Fonts | Control::Words => match rows(setting, cx) {
                Some(rows) => row.below(rows),
                None => row,
            },
            Control::Origins => row.below(self.origins.clone()),
            _ => row,
        };
        match can_reset(setting, cx) {
            true => row.on_reset(|_, _, cx| {
                // The name comes from the list.
                let _ = reset_setting(setting.name, cx);
            }),
            false => row,
        }
    }

    /// The last row of a section, that opens a page with more of it.
    fn more(&self, page: Page, cx: &mut Context<Self>) -> SettingRow {
        let title = match page {
            Page::Tabs => "More about tabs",
            Page::Panes => "More about panes",
            _ => "More about fonts",
        };
        setting_row(title)
            .on_open(cx.listener(move |this, _, window, cx| this.go(page.into(), window, cx)))
    }

    fn before(&mut self, page: Page, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut cards = Vec::new();
        if let Some(problem) = &self.problem {
            cards.push(problem_card(problem.clone(), None, cx));
        }
        if let Some(problem) = settings_problem(cx) {
            cards.push(problem_card(problem, settings_file(cx), cx));
        }
        if page == Page::Themes {
            for mistake in Themes::get(cx).mistakes() {
                let file = Some(mistake.file.clone());
                cards.push(problem_card(mistake.text.clone(), file, cx));
            }
        }
        if matches!(page, Page::Terminal | Page::Fonts) {
            cards.push(sample(cx).into_any_element());
        }
        if page == Page::Server {
            cards.push(self.server.clone().into_any_element());
            cards.push(self.access.clone().into_any_element());
        }
        if page == Page::RemoteHosts {
            cards.push(self.hosts.clone().into_any_element());
        }
        if page == Page::Diagnostics {
            cards.push(self.diagnostics.clone().into_any_element());
        }
        if page == Page::Integrations {
            cards.extend(self.agents(cx));
        }
        cards
    }

    fn after(&mut self, page: Page, cx: &mut Context<Self>) -> Option<AnyElement> {
        match page {
            Page::General => Some(self.about_app(cx)),
            Page::Themes => Some(self.theme_files(cx)),
            Page::QuickTerminal => Some(desktop_shortcuts()),
            Page::RemoteHosts => Some(self.agent.clone().into_any_element()),
            _ => None,
        }
    }

    /// How many settings of the page have changed, and the way back.
    fn footer(&self, page: Page, cx: &mut Context<Self>) -> Option<AnyElement> {
        let count = list::settings_of(page)
            .filter(|setting| can_reset(setting, cx))
            .count();
        if count == 0 {
            return None;
        }
        let text = match count {
            1 => "One setting of this page is not the default.".to_owned(),
            count => format!("{count} settings of this page are not the default."),
        };
        let reset = button("reset-page", "Reset Page…", PillKind::Quiet).on_click(cx.listener(
            move |this, _, window, cx| {
                let question = Question {
                    title: format!("Reset {}?", page.title()).into(),
                    text: "Its settings go back to what they are in a new dinorex.".into(),
                    button: "Reset".into(),
                    act: Rc::new(move |_, cx| reset_settings(list::settings_of(page), cx)),
                };
                this.ask(question, window, cx);
            },
        ));
        let footer = div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(10.))
            .text_role(TextRole::Caption)
            .text_color(Theme::get(cx).surfaces.text_secondary)
            .child(text)
            .child(reset);
        Some(footer.into_any_element())
    }

    /// The versions, and the file of the settings.
    fn about_app(&self, cx: &mut Context<Self>) -> AnyElement {
        let version = setting_row("Version")
            .about(format!("dinorex {}", env!("CARGO_PKG_VERSION")))
            .control(row_button(
                "debug-info",
                "Copy Debug Info",
                files::copy_debug_info,
            ));
        let changed = list::settings().filter(|setting| setting.is_ready());
        let changed = changed.filter(|setting| can_reset(setting, cx));
        let count = changed.count();
        let show = button("show-changed", "Show", PillKind::Quiet)
            .disabled(count == 0)
            .on_click(cx.listener(|this, _, window, cx| this.search_for(CHANGED, window, cx)));
        let changed = setting_row("Changed settings")
            .about(match count {
                0 => "Everything is as in a new dinorex.".to_owned(),
                1 => "One is not the default.".to_owned(),
                count => format!("{count} are not the default."),
            })
            .control(show);
        let reset = button("reset-all", "Reset All…", PillKind::Quiet)
            .disabled(count == 0)
            .on_click(cx.listener(|this, _, window, cx| {
                let question = Question {
                    title: "Reset All Settings?".into(),
                    text: "Shortcuts and themes of yours stay.".into(),
                    button: "Reset".into(),
                    act: Rc::new(|_, cx| reset_settings(list::settings(), cx)),
                };
                this.ask(question, window, cx);
            }));
        let file = settings_file(cx).map(|file| {
            let open = file.clone();
            setting_row("Settings file")
                .about(files::short(&file))
                .control(row_button("open-settings", "Open", move |_, cx| {
                    files::open_settings_file(&open, cx)
                }))
        });
        let card: Card = card()
            .child(version)
            .child(changed)
            .children(file)
            .child(setting_row("Start again").control(reset));
        card_section("dinorex", card).into_any_element()
    }
}

/// Whether the row of a setting does something now.
pub fn is_shown(setting: &Setting, cx: &App) -> bool {
    let is_there = match setting.name {
        "themes.system.omarchy" => Themes::get(cx).has_omarchy(),
        MADE_UP_STYLES => missing_styles(Settings::get(cx), cx.text_system()) != (false, false),
        _ => true,
    };
    is_there && setting.is_ready() && (setting.applies)(Settings::get(cx))
}

/// The second line of a setting.
fn about(setting: &Setting, cx: &App) -> SharedString {
    if setting.name != MADE_UP_STYLES {
        return setting.description.into();
    }
    let settings = Settings::get(cx);
    let (missing, are_drawn) = match missing_styles(settings, cx.text_system()) {
        (true, true) => ("bold and no italic", "They are"),
        (true, false) => ("bold", "It is"),
        _ => ("italic", "It is"),
    };
    let (font, made) = (&settings.terminal_font, settings.terminal_made_up_styles);
    let then = match made {
        true => format!("{are_drawn} drawn from the regular one."),
        false => "The text stays regular.".to_owned(),
    };
    format!("{font} has no {missing}. {then}").into()
}

/// Something wrong, with the file where it is.
pub fn problem_card(text: impl Into<SharedString>, file: Option<PathBuf>, cx: &App) -> AnyElement {
    let theme = Theme::get(cx);
    let icon = Icon::Warning.view(px(14.));
    let open = file.map(|file| {
        // Several files can be wrong.
        let id = SharedString::from(file.display().to_string());
        button(id, "Open File", PillKind::Quiet)
            .on_click(move |_, _, cx| files::open_file(&file, cx))
    });
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(12.))
        .py(px(9.))
        .rounded(px(12.))
        .bg(theme.palette.warning.opacity(0.14))
        .text_role(TextRole::CardText)
        .child(icon.text_color(theme.palette.warning))
        .child(div().flex_1().min_w_0().child(text.into()))
        .children(open)
        .into_any_element()
}

/// The page and the section that some results are from. A click goes there.
pub fn place_title(
    section: &'static Section,
    search: &str,
    cx: &mut Context<Screen>,
) -> AnyElement {
    let title = format!("{} › {}", section.page.title(), section.title);
    let first = section.settings.iter().find(|setting| setting.is_ready());
    let route = first.map_or(Route::from(section.page), Route::from);
    div()
        .id(SharedString::from(title.clone()))
        .hover(|title| title.underline())
        .on_click(cx.listener(move |this, _, window, cx| this.go(route, window, cx)))
        .child(marked_text(title, search, cx))
        .into_any_element()
}
