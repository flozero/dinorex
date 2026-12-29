//! Changes the colors of a theme. The window shows them at once, and the file has them once the
//! user saves.

use super::controls::{change, theme_setting};
use super::screen::{INSET, Screen};
use super::themes::preview;
use dinorex_ui::controls::{
    ColorField, ColorPicked, button, card, card_section, setting_row, text_box,
};
use dinorex_ui::settings::list;
use dinorex_ui::themes::{ThemeFile, save_theme, show_draft, themes_folder};
use dinorex_ui::{PillKind, ShowBar, TerminalColors, TextRole, Theme, Typography, scroll_bar};
use gpui::{
    AppContext, Context, Entity, IntoElement, ParentElement, Render, ScrollHandle, SharedString,
    Styled, WeakEntity, Window, div, prelude::*, px,
};
use gpui_base::input::InputState;
use std::time::{Duration, Instant};

/// Changes of the same color closer than this are one step for Undo: a slider that moves.
const ONE_STEP: Duration = Duration::from_millis(700);

/// A color of the theme.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Background,
    Text,
    Cursor,
    CursorText,
    Selection,
    SelectedText,
    /// One of the 16 numbered ones.
    Ansi(usize),
}

impl Part {
    const BASE: [(&'static str, [Self; 2]); 3] = [
        ("Background and text", [Self::Background, Self::Text]),
        ("Cursor and text under it", [Self::Cursor, Self::CursorText]),
        (
            "Selection and text in it",
            [Self::Selection, Self::SelectedText],
        ),
    ];

    const NAMES: [&'static str; 8] = [
        "Black", "Red", "Green", "Yellow", "Blue", "Magenta", "Cyan", "White",
    ];

    fn of(self, colors: &mut TerminalColors) -> &mut u32 {
        match self {
            Self::Background => &mut colors.background,
            Self::Text => &mut colors.foreground,
            Self::Cursor => &mut colors.cursor,
            Self::CursorText => &mut colors.cursor_text,
            Self::Selection => &mut colors.selection,
            Self::SelectedText => &mut colors.selection_text,
            Self::Ansi(index) => &mut colors.ansi[index],
        }
    }
}

/// The colors before each change.
#[derive(Default)]
struct Steps {
    before: Vec<TerminalColors>,
    last: Option<(Part, Instant)>,
}

impl Steps {
    fn note(&mut self, part: Part, before: &TerminalColors, now: Instant) {
        let is_same = self
            .last
            .is_some_and(|(last, at)| last == part && now.duration_since(at) < ONE_STEP);
        if !is_same {
            self.before.push(before.clone());
        }
        self.last = Some((part, now));
    }

    fn undo(&mut self) -> Option<TerminalColors> {
        self.last = None;
        self.before.pop()
    }
}

pub struct ThemeEditor {
    screen: WeakEntity<Screen>,
    theme: ThemeFile,
    colors: TerminalColors,
    steps: Steps,
    name: Entity<InputState>,
    fields: Vec<(Part, Entity<ColorField>)>,
    problem: Option<SharedString>,
    scroll: ScrollHandle,
}

impl ThemeEditor {
    /// A theme without a file is a new one, not saved yet.
    pub fn new(
        theme: ThemeFile,
        screen: WeakEntity<Screen>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut colors = theme.colors.clone();
        let base = Part::BASE.into_iter().flat_map(|(_, parts)| parts);
        let parts = base.chain((0..16).map(Part::Ansi));
        let fields = parts.map(|part| {
            let color = *part.of(&mut colors);
            let field = cx.new(|cx| ColorField::new(color, window, cx));
            cx.subscribe(&field, move |this, _, ColorPicked(color), cx| {
                this.set(part, *color, cx)
            })
            .detach();
            (part, field)
        });
        let fields = fields.collect();
        let name = theme.name.clone();
        show_draft(Some(colors.clone()), cx);
        Self {
            screen,
            theme,
            colors,
            steps: Steps::default(),
            name: cx.new(|cx| InputState::new(window, cx).default_value(name)),
            fields,
            problem: None,
            scroll: ScrollHandle::new(),
        }
    }

    fn set(&mut self, part: Part, color: u32, cx: &mut Context<Self>) {
        self.steps.note(part, &self.colors, Instant::now());
        *part.of(&mut self.colors) = color;
        self.show(cx);
        cx.notify();
    }

    pub fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(before) = self.steps.undo() else {
            return;
        };
        self.colors = before;
        for (part, field) in &self.fields {
            let color = *part.of(&mut self.colors);
            field.update(cx, |field, cx| field.set_color(color, window, cx));
        }
        self.show(cx);
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_owned();
        let saved = match themes_folder() {
            Some(folder) => save_theme(&self.theme, &name, self.colors.clone(), &folder, cx),
            None => Err("There is no folder for themes.".to_owned()),
        };
        if let Err(problem) = saved {
            self.problem = Some(problem.into());
            return cx.notify();
        }
        // A new theme was made to be used.
        if self.theme.file.is_none() {
            let setting = theme_setting(self.theme.is_dark());
            if let Some(setting) = list::find(setting) {
                change(setting, name, cx);
            }
        }
        self.leave(window, cx);
    }

    fn leave(&self, window: &mut Window, cx: &mut Context<Self>) {
        let screen = self.screen.clone();
        window.defer(cx, move |window, cx| {
            // It fails when the window has closed.
            let _ = screen.update(cx, |screen, cx| screen.close_editor(window, cx));
        });
    }

    /// The window has these colors.
    pub fn show(&self, cx: &mut Context<Self>) {
        show_draft(Some(self.colors.clone()), cx);
    }

    /// The window has its own theme again.
    pub fn hide(&self, cx: &mut Context<Self>) {
        show_draft(None, cx);
    }

    pub fn has_changes(&self) -> bool {
        !self.steps.before.is_empty()
    }

    fn field(&self, wanted: Part) -> Option<Entity<ColorField>> {
        let mut fields = self.fields.iter();
        let (_, field) = fields.find(|(part, _)| *part == wanted)?;
        Some(field.clone())
    }

    fn row(&self, title: &'static str, parts: [Part; 2]) -> impl IntoElement + use<> {
        let fields = parts.into_iter().filter_map(|part| self.field(part));
        let fields: Vec<_> = fields.collect();
        setting_row(title).control(div().flex().gap(px(12.)).children(fields))
    }

    fn footer(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let danger = Theme::get(cx).palette.danger;
        let undo = button("undo", "Undo", PillKind::Quiet)
            .disabled(!self.has_changes())
            .on_click(cx.listener(|this, _, window, cx| this.undo(window, cx)));
        let cancel = button("cancel", "Cancel", PillKind::Quiet)
            .on_click(cx.listener(|this, _, window, cx| this.leave(window, cx)));
        let save = button("save", "Save", PillKind::Main)
            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)));
        let problem = self.problem.clone().map(|problem| {
            div()
                .text_role(TextRole::Caption)
                .text_color(danger)
                .child(problem)
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .px(INSET)
            .py(px(10.))
            .child(undo)
            .child(div().flex_1().min_w_0().children(problem))
            .child(cancel)
            .child(save)
    }
}

impl Render for ThemeEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = text_box(&self.name, px(220.), window, cx);
        let sample = preview(&self.colors).h(px(64.));
        let first = card()
            .child(setting_row("Name").control(name))
            .child(div().p(px(10.)).child(sample));
        let base = Part::BASE.map(|(title, parts)| self.row(title, parts));
        let numbered = Part::NAMES.into_iter().enumerate();
        let numbered = numbered
            .map(|(index, name)| self.row(name, [Part::Ansi(index), Part::Ansi(index + 8)]));
        let numbered: Vec<_> = numbered.collect();
        let page = div()
            .flex()
            .flex_col()
            .gap(px(22.))
            .px(INSET)
            .pb(INSET)
            .child(first)
            .child(card_section("Main colors", card().children(base)))
            .child(card_section(
                "Numbered colors, normal and bright",
                card().children(numbered),
            ));
        let page = div()
            .id("editor")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(page);
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                scroll_bar("bar", page, &self.scroll, ShowBar::Always, cx)
                    .flex_1()
                    .min_h_0(),
            )
            .child(self.footer(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dinorex_ui::Themes;

    #[test]
    fn a_slider_is_one_step_to_undo() {
        let themes = Themes::default();
        let mut colors = themes.find("Nord").expect("a theme").colors.clone();
        let first = colors.clone();
        let (mut steps, start) = (Steps::default(), Instant::now());
        let mut set = |part: Part, color: u32, after: u64| {
            let now = start + Duration::from_millis(after);
            steps.note(part, &colors, now);
            *part.of(&mut colors) = color;
        };
        set(Part::Text, 1, 0);
        set(Part::Text, 2, 100);
        set(Part::Text, 3, 200);
        set(Part::Ansi(3), 4, 300);
        let before = steps.undo().expect("a step");
        assert_eq!((before.foreground, before.ansi[3]), (3, first.ansi[3]));
        assert_eq!(steps.undo(), Some(first));
        assert_eq!(steps.undo(), None);
    }
}
