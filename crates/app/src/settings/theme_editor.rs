//! Changes the colors of a theme. The window shows them at once, and the file has them once the
//! user saves.

use super::controls::{change, theme_setting};
use super::screen::{INSET, Screen};
use dinorex_term_view::sample;
use dinorex_ui::controls::{
    Card, ColorField, ColorPicked, button, card, card_section, setting_row, text_box,
};
use dinorex_ui::settings::list;
use dinorex_ui::themes::{ThemeFile, save_theme, show_draft, themes_folder};
use dinorex_ui::{
    Icon, PillKind, ShowBar, TerminalColors, TextRole, Theme, Tooltip, Typography, icon_button,
    scroll_bar,
};
use gpui::{
    App, AppContext, Context, Entity, IntoElement, ParentElement, Pixels, Render, ScrollHandle,
    SharedString, Styled, WeakEntity, Window, div, prelude::*, px, rgb, transparent_black,
};
use gpui_base::input::InputState;
use std::hash::{BuildHasher, RandomState};
use std::time::{Duration, Instant};

/// Changes of the same color closer than this are one step for Undo: a slider that moves.
const ONE_STEP: Duration = Duration::from_millis(700);

/// 24 of them on a line of the card.
const SQUARE: Pixels = px(16.);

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
    /// One of the others, up to 255.
    Other(u8),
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

    /// `None` for one that the theme may not have.
    fn of(self, colors: &mut TerminalColors) -> Option<&mut u32> {
        let color = match self {
            Self::Background => &mut colors.background,
            Self::Text => &mut colors.foreground,
            Self::Cursor => &mut colors.cursor,
            Self::CursorText => &mut colors.cursor_text,
            Self::Selection => &mut colors.selection,
            Self::SelectedText => &mut colors.selection_text,
            Self::Ansi(index) => &mut colors.ansi[index],
            Self::Other(_) => return None,
        };
        Some(color)
    }

    fn set(self, theme: &mut ThemeFile, color: u32) {
        if let Self::Other(index) = self {
            theme.set_numbered(index, Some(color));
        } else if let Some(place) = self.of(&mut theme.colors) {
            *place = color;
        }
    }
}

/// The theme before each change.
#[derive(Default)]
struct Steps {
    before: Vec<ThemeFile>,
    last: Option<(Part, Instant)>,
}

impl Steps {
    fn note(&mut self, part: Part, before: &ThemeFile, now: Instant) {
        let is_same = self
            .last
            .is_some_and(|(last, at)| last == part && now.duration_since(at) < ONE_STEP);
        if !is_same {
            self.before.push(before.clone());
        }
        self.last = Some((part, now));
    }

    fn undo(&mut self) -> Option<ThemeFile> {
        self.last = None;
        self.before.pop()
    }
}

/// A color from 16 to 255, as the windows show it.
fn shown(index: u8, cx: &App) -> u32 {
    Theme::get(cx).terminal.numbered(index).unwrap_or_default()
}

/// Two words, such as `Quiet Harbor`.
fn made_up_name(random: u64) -> String {
    const FIRST: [&str; 16] = [
        "Amber", "Bright", "Calm", "Copper", "Distant", "Early", "Frosted", "Golden", "Hidden",
        "Late", "Mossy", "Pale", "Quiet", "Silver", "Velvet", "Wild",
    ];
    const SECOND: [&str; 16] = [
        "Beacon", "Canyon", "Dusk", "Ember", "Forest", "Garden", "Harbor", "Island", "Lagoon",
        "Meadow", "Orchard", "Prairie", "Reef", "Summit", "Tide", "Winter",
    ];
    let word = |words: [&'static str; 16], bits: u64| words[(bits % 16) as usize];
    format!("{} {}", word(FIRST, random), word(SECOND, random >> 4))
}

pub struct ThemeEditor {
    screen: WeakEntity<Screen>,
    /// As it is saved.
    theme: ThemeFile,
    changed: ThemeFile,
    steps: Steps,
    name: Entity<InputState>,
    fields: Vec<(Part, Entity<ColorField>)>,
    /// The color from 16 to 255 that can be changed now.
    other: Option<(u8, Entity<ColorField>)>,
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
        let fields = parts.filter_map(|part| {
            let color = *part.of(&mut colors)?;
            Some((part, Self::color_field(part, color, window, cx)))
        });
        let fields = fields.collect();
        let name = theme.name.clone();
        show_draft(Some(theme.clone()), cx);
        Self {
            screen,
            changed: theme.clone(),
            theme,
            steps: Steps::default(),
            name: cx.new(|cx| InputState::new(window, cx).default_value(name)),
            fields,
            other: None,
            problem: None,
            scroll: ScrollHandle::new(),
        }
    }

    fn color_field(
        part: Part,
        color: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<ColorField> {
        let field = cx.new(|cx| ColorField::new(color, window, cx));
        cx.subscribe(&field, move |this, _, ColorPicked(color), cx| {
            this.set(part, *color, cx)
        })
        .detach();
        field
    }

    fn set(&mut self, part: Part, color: u32, cx: &mut Context<Self>) {
        self.steps.note(part, &self.changed, Instant::now());
        part.set(&mut self.changed, color);
        self.show(cx);
        cx.notify();
    }

    pub fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(before) = self.steps.undo() else {
            return;
        };
        self.changed = before;
        for (part, field) in &self.fields {
            if let Some(color) = part.of(&mut self.changed.colors) {
                field.update(cx, |field, cx| field.set_color(*color, window, cx));
            }
        }
        self.show(cx);
        self.show_other(window, cx);
        cx.notify();
    }

    /// The user wants to change this one, from 16 to 255.
    fn choose_other(&mut self, index: u8, window: &mut Window, cx: &mut Context<Self>) {
        let color = shown(index, cx);
        let field = Self::color_field(Part::Other(index), color, window, cx);
        self.other = Some((index, field));
        cx.notify();
    }

    /// The color follows the first 16 again.
    fn give_back(&mut self, index: u8, window: &mut Window, cx: &mut Context<Self>) {
        self.steps.before.push(self.changed.clone());
        self.steps.last = None;
        self.changed.set_numbered(index, None);
        self.show(cx);
        self.show_other(window, cx);
        cx.notify();
    }

    fn show_other(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((index, field)) = &self.other {
            let color = shown(*index, cx);
            field.update(cx, |field, cx| field.set_color(color, window, cx));
        }
    }

    fn make_up_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Its keys are chosen at random.
        let random = RandomState::new().hash_one(());
        let name = made_up_name(random);
        self.name
            .update(cx, |field, cx| field.set_value(name, window, cx));
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_owned();
        let saved = match themes_folder() {
            Some(folder) => save_theme(&self.theme, &name, self.changed.clone(), &folder, cx),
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
        show_draft(Some(self.changed.clone()), cx);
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

    /// A square for each color from 16 to 255, and the one that the user chose.
    fn others(&self, cx: &mut Context<Self>) -> Card {
        let text = Theme::get(cx).surfaces.text;
        let chosen = self.other.as_ref().map(|(index, _)| *index);
        let square = |index: u8| {
            let edge = match chosen == Some(index) {
                true => text,
                false => transparent_black(),
            };
            div()
                .id(usize::from(index))
                .size(SQUARE)
                .rounded(px(3.))
                .border_2()
                .border_color(edge)
                .bg(rgb(shown(index, cx)))
                .when(self.changed.chooses(index), |square| {
                    square
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(div().size(px(4.)).rounded(px(2.)).bg(text))
                })
        };
        let squares: Vec<_> = (16..=255).map(square).collect();
        let squares = (16..=255).zip(squares).map(|(index, square)| {
            square.on_click(
                cx.listener(move |this, _, window, cx| this.choose_other(index, window, cx)),
            )
        });
        let squares: Vec<_> = squares.collect();
        let grid = div()
            .flex()
            .flex_wrap()
            .gap(px(2.6))
            .p(px(10.))
            .children(squares);
        let row = self.other.as_ref().map(|(index, field)| {
            let index = *index;
            let row = setting_row(format!("Color {index}")).control(field.clone());
            match self.changed.chooses(index) {
                true => row.on_reset(
                    cx.listener(move |this, _, window, cx| this.give_back(index, window, cx)),
                ),
                false => row.about("It follows the first 16 until you change it."),
            }
        });
        let hint = "The others follow the first 16. A dot is on the ones that do not.";
        let row = row.unwrap_or_else(|| setting_row("Choose one to change it").about(hint));
        card().child(row).child(grid)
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
        let dice = icon_button("dice", Icon::Dice)
            .page()
            .tooltip(Tooltip::new("Make Up a Name"))
            .on_click(cx.listener(|this, _, window, cx| this.make_up_name(window, cx)));
        let name = div().flex().gap(px(6.)).child(dice).child(name);
        let sample = sample(cx);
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
            ))
            .child(card_section("Colors 16 to 255", self.others(cx)));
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
    fn a_made_up_name_has_two_words() {
        assert_eq!(made_up_name(0), "Amber Beacon");
        assert_eq!(made_up_name(u64::MAX), "Wild Winter");
    }

    #[test]
    fn a_slider_is_one_step_to_undo() {
        let themes = Themes::default();
        let mut theme = themes.find("Nord").expect("a theme").clone();
        let first = theme.clone();
        let (mut steps, start) = (Steps::default(), Instant::now());
        let mut set = |part: Part, color: u32, after: u64| {
            let now = start + Duration::from_millis(after);
            steps.note(part, &theme, now);
            part.set(&mut theme, color);
        };
        set(Part::Text, 1, 0);
        set(Part::Text, 2, 100);
        set(Part::Text, 3, 200);
        set(Part::Ansi(3), 4, 300);
        set(Part::Other(99), 5, 400);
        let before = steps.undo().expect("a step");
        assert_eq!((before.colors.ansi[3], before.chooses(99)), (4, false));
        let before = steps.undo().expect("a step");
        assert_eq!(
            (before.colors.foreground, before.colors.ansi[3]),
            (3, first.colors.ansi[3])
        );
        assert_eq!(steps.undo(), Some(first));
        assert_eq!(steps.undo(), None);
    }
}
