//! The themes on their page: a sample of each one, and what can be done with their files.

use super::controls::{change, theme_setting};
use super::files::{open_themes_folder, short};
use super::screen::{Question, Screen};
use super::theme_editor::ThemeEditor;
use crate::workspace::Workspace;
use dinorex_ui::controls::{button, card, card_section, setting_row};
use dinorex_ui::settings::list::{Page, Setting};
use dinorex_ui::settings::reset_setting;
use dinorex_ui::themes::{ThemeFile, free_name, remove_theme, themes_folder};
use dinorex_ui::{PillKind, Settings, TerminalColors, TextRole, Theme, Themes, Typography};
use gpui::{
    AnyElement, App, AppContext, Context, Entity, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, SharedString, Styled, WeakEntity, Window, div, prelude::*, px, rgb,
};
use std::rc::Rc;

/// Every theme for light or for dark. A click takes it.
pub fn gallery(
    setting: &'static Setting,
    dark: bool,
    workspace: &WeakEntity<Workspace>,
    cx: &App,
) -> impl IntoElement + use<> {
    let settings = Settings::get(cx);
    let chosen = match dark {
        true => settings.dark_theme.clone(),
        false => settings.light_theme.clone(),
    };
    let themes = Themes::get(cx)
        .iter()
        .filter(|theme| theme.is_dark() == dark);
    let samples = themes.map(|theme| sample(setting, theme, theme.name == chosen, workspace, cx));
    let samples: Vec<_> = samples.collect();
    div()
        .flex()
        .flex_wrap()
        .gap(px(10.))
        .pt(px(4.))
        .children(samples)
}

fn sample(
    setting: &'static Setting,
    theme: &ThemeFile,
    is_chosen: bool,
    workspace: &WeakEntity<Workspace>,
    cx: &App,
) -> impl IntoElement + use<> {
    let now = Theme::get(cx);
    let edge = match is_chosen {
        true => now.palette.accent_solid,
        false => now.surfaces.text.opacity(0.12),
    };
    let name = theme.name.clone();
    let (workspace, about) = (workspace.clone(), theme.name.clone());
    div()
        .id(SharedString::from(format!("theme {name}")))
        .w(px(106.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .on_click(move |_, _, cx| change(setting, name.as_ref(), cx))
        .on_mouse_down(
            MouseButton::Right,
            move |event: &MouseDownEvent, window, cx| {
                // The row around it has a menu too.
                cx.stop_propagation();
                // It fails when the window has closed.
                let _ = workspace.update(cx, |workspace, cx| {
                    workspace.open_theme_menu(&about, event.position, window, cx)
                });
            },
        )
        .child(
            div()
                .p(px(1.))
                .rounded(px(8.))
                .border_2()
                .border_color(edge)
                .child(preview(&theme.colors).h(px(54.))),
        )
        .child(
            div()
                .truncate()
                .text_center()
                .text_role(TextRole::Caption)
                .child(theme.name.clone()),
        )
}

/// A few bars of color, as lines of a program.
pub fn preview(colors: &TerminalColors) -> gpui::Div {
    let bar = |color: u32, width: f32| div().h(px(4.)).w(px(width)).rounded(px(2.)).bg(rgb(color));
    let line = |bars: [(u32, f32); 3]| {
        let bars = bars.map(|(color, width)| bar(color, width));
        div().flex().gap(px(4.)).children(bars)
    };
    let (text, ansi) = (colors.foreground, &colors.ansi);
    div()
        .flex()
        .flex_col()
        .justify_center()
        .gap(px(5.))
        .px(px(8.))
        .overflow_hidden()
        .rounded(px(5.))
        .bg(rgb(colors.background))
        .child(line([(ansi[2], 10.), (ansi[4], 26.), (text, 18.)]))
        .child(line([(text, 30.), (ansi[3], 14.), (ansi[1], 12.)]))
        .child(line([(ansi[5], 16.), (ansi[6], 22.), (colors.cursor, 5.)]))
}

/// Goes back to the default theme where this one was chosen.
fn leave(theme: &str, cx: &mut App) -> Result<(), String> {
    let settings = Settings::get(cx);
    let (light, dark) = (settings.light_theme == theme, settings.dark_theme == theme);
    if light {
        reset_setting(theme_setting(false), cx)?;
    }
    if dark {
        reset_setting(theme_setting(true), cx)?;
    }
    Ok(())
}

impl Screen {
    /// What can be done with the theme on screen, and with the folder of the user.
    pub(super) fn theme_files(&self, cx: &mut Context<Self>) -> AnyElement {
        let themes = Themes::get(cx);
        let settings = Settings::get(cx);
        let name = match Theme::get(cx).dark {
            true => &settings.dark_theme,
            false => &settings.light_theme,
        };
        let theme = themes.find(name).filter(|_| !settings.follow_omarchy);
        let theme = theme.cloned();
        let current = theme.map(|theme| self.current_theme(&theme, cx));
        let mut card = card().children(current);
        let import = button("import", "Import…", PillKind::Quiet)
            .on_click(cx.listener(|this, _, window, cx| this.choose_themes(window, cx)));
        card = card.child(
            setting_row("Import a theme")
                .about("A file of Ghostty or iTerm2. You can also drop it here.")
                .control(import),
        );
        card = card.children(self.ghostty_row(cx));
        if let Some(folder) = themes_folder() {
            let open = folder.clone();
            let open = button("folder", "Open", PillKind::Quiet)
                .on_click(move |_, _, cx| open_themes_folder(&open, cx));
            let row = setting_row("Folder of your themes").about(short(&folder));
            card = card.child(row.control(open));
        }
        card_section("Your themes", card).into_any_element()
    }

    fn current_theme(&self, theme: &ThemeFile, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_ours = theme.file.is_none();
        let (edited, copied, removed) = (theme.clone(), theme.clone(), theme.clone());
        let edit = (!is_ours).then(|| {
            button("edit", "Edit…", PillKind::Quiet).on_click(
                cx.listener(move |this, _, window, cx| this.edit_theme(edited.clone(), window, cx)),
            )
        });
        let copy = button("copy", "Edit a Copy…", PillKind::Quiet)
            .on_click(cx.listener(move |this, _, window, cx| this.edit_copy(&copied, window, cx)));
        let remove = (!is_ours).then(|| {
            button("remove", "Remove…", PillKind::Quiet).on_click(cx.listener(
                move |this, _, window, cx| this.ask_to_remove(removed.clone(), window, cx),
            ))
        });
        let about = match is_ours {
            true => "It comes with dinorex.",
            false => "It is yours.",
        };
        setting_row(theme.name.clone()).about(about).control(
            div()
                .flex()
                .gap(px(6.))
                .children(edit)
                .child(copy)
                .children(remove),
        )
    }

    pub fn edit_copy(&mut self, theme: &ThemeFile, window: &mut Window, cx: &mut Context<Self>) {
        let copy = theme.copy(free_name(&theme.name, Themes::get(cx)));
        self.edit_theme(copy, window, cx);
    }

    pub fn ask_to_remove(&mut self, theme: ThemeFile, window: &mut Window, cx: &mut Context<Self>) {
        let screen = cx.weak_entity();
        let question = Question {
            title: format!("Remove {}?", theme.name).into(),
            text: "Its file is deleted.".into(),
            button: "Remove".into(),
            act: Rc::new(move |_, cx| {
                if let Err(problem) = remove_theme(&theme).and_then(|()| leave(&theme.name, cx)) {
                    // It fails when the window has closed.
                    let _ = screen.update(cx, |screen, cx| {
                        screen.problem = Some(problem.into());
                        cx.notify();
                    });
                }
            }),
        };
        self.ask(question, window, cx);
    }

    /// Opens the editor in place of the page.
    pub fn edit_theme(&mut self, theme: ThemeFile, window: &mut Window, cx: &mut Context<Self>) {
        self.go(Page::Themes.into(), window, cx);
        let screen = cx.weak_entity();
        self.editor = Some(cx.new(|cx| ThemeEditor::new(theme, screen, window, cx)));
        cx.notify();
    }

    /// For Escape, that is easy to press by mistake.
    pub(super) fn ask_to_close_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let has_changes = |editor: &Entity<ThemeEditor>| editor.read(cx).has_changes();
        if !self.editor.as_ref().is_some_and(has_changes) {
            return self.close_editor(window, cx);
        }
        let screen = cx.weak_entity();
        let question = Question {
            title: "Forget the Changes?".into(),
            text: "The theme stays as it was before you edited it.".into(),
            button: "Forget".into(),
            act: Rc::new(move |window, cx| {
                // It fails when the window has closed.
                let _ = screen.update(cx, |screen, cx| screen.close_editor(window, cx));
            }),
        };
        self.ask(question, window, cx);
    }

    pub(super) fn close_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.editor.take() {
            editor.update(cx, |editor, cx| editor.hide(cx));
        }
        gpui::Focusable::focus_handle(self, cx).focus(window, cx);
        cx.notify();
    }
}
