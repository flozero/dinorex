//! One row of a picker.

use super::search::{Marks, Place};
use super::state::RowId;
use super::{Item, ItemIcon, Mode, Picker, Sizes};
use crate::{Icon, TextRole, Theme, Typography, attention_dot, fading_text, text_width, tile_deck};
use gpui::{
    AnyElement, ClickEvent, Context, Div, ElementId, Hsla, MouseMoveEvent, Pixels, SharedString,
    Svg, Window, div, prelude::*, px,
};

const ICON: Pixels = px(13.);
const TILE: Pixels = px(16.);
const TICK: Pixels = px(14.);
const CHEVRON: Pixels = px(14.);
/// What is empty on each side of the chevron in its square.
const CHEVRON_SIDE: Pixels = px(4.);
/// Between what is on the right of a row.
const GAP: Pixels = px(8.);
/// Of a row that cannot be chosen.
const DIMMED: f32 = 0.45;

/// The colors of a row, selected or not.
#[derive(Clone, Copy)]
struct Colors {
    text: Hsla,
    quiet: Hsla,
    mark: Hsla,
}

/// What is before the title.
enum Start {
    Nothing,
    /// Keeps the titles of the other rows in line.
    Space,
    Tick(bool),
    Check,
    Icon(ItemIcon),
}

impl Picker {
    pub(super) fn item_row(
        &mut self,
        index: usize,
        place: Place,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let marks = self.current_mut().marks(place);
        let state = self.current();
        let item = state.page.sections[place.0].items[place.1].clone();
        let colors = self.colors(index, cx);
        let start = match () {
            _ if state.has_ticks() => Start::Tick(state.is_ticked(&item)),
            _ if self.kind.checks_on_left() && item.checked => Start::Check,
            _ => match item.icon {
                Some(icon) => Start::Icon(icon),
                None if self.has_start_column() => Start::Space,
                None => Start::Nothing,
            },
        };
        let number = state.number_of(index);
        let shortcut = item
            .shortcut
            .clone()
            .or_else(|| number.map(|number| format!("Ctrl+{number}").into()));
        let checks_on_right = item.checked && !state.has_ticks() && !self.kind.checks_on_left();
        self.row(index, RowId::Item(item.id.clone()), cx)
            .when(item.disabled.is_some(), |row| row.opacity(DIMMED))
            .child(start_of_row(start, self.sizes(), colors, window, cx))
            .children(icon_after_tick(&item, state.has_ticks(), colors))
            .child(texts(&item, marks, colors))
            .children(item.marked.then(|| attention_dot(cx).bg(colors.mark)))
            .children(item.detail.map(|detail| quiet(detail, colors)))
            .children(shortcut.map(|keys| quiet(keys, colors)))
            .children(checks_on_right.then(|| Icon::Check.view(ICON).text_color(colors.text)))
            .children(item.opens_page.then(|| {
                Icon::ChevronRight
                    .view(CHEVRON)
                    .mx(-CHEVRON_SIDE)
                    .text_color(colors.quiet)
            }))
            .into_any_element()
    }

    /// The row that confirms the typed text.
    pub(super) fn typed_row(
        &mut self,
        index: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = self.current();
        let (Mode::Text { confirm } | Mode::OneOrText { confirm }) = &state.page.mode else {
            return div().into_any_element();
        };
        let title = match state.typed.trim() {
            "" => confirm.clone(),
            _ if state.page.secret => confirm.clone(),
            typed => format!("{confirm} “{typed}”").into(),
        };
        let start = match self.has_start_column() {
            true => Start::Space,
            false => Start::Nothing,
        };
        let is_invalid = state.invalid.is_some();
        let colors = self.colors(index, cx);
        self.row(index, RowId::Typed, cx)
            .when(is_invalid, |row| row.opacity(DIMMED))
            .child(start_of_row(start, self.sizes(), colors, window, cx))
            .child(div().flex_1().min_w_0().child(fading_text(title)))
            .into_any_element()
    }

    fn row(&self, index: usize, row: RowId, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let sizes = self.sizes();
        let selected = self.current().selected == Some(index);
        let selection = Theme::get(cx).surfaces.selection;
        // A press and a release on two items is not a click.
        let id: ElementId = match &row {
            RowId::Item(id) => id.clone().into(),
            RowId::Typed => ("typed", 0usize).into(),
        };
        let hovered = self.shown(row);
        let clicked = hovered.clone();
        div()
            .id(id)
            .flex()
            .size_full()
            .items_center()
            .gap(GAP)
            .px(sizes.row_padding)
            .rounded(sizes.row_radius)
            .when(selected, |row| row.bg(selection))
            .text_role(TextRole::Row)
            .text_color(self.colors(index, cx).text)
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                if this.pointer_moved(event.position) {
                    this.hover(&hovered, cx);
                }
            }))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                this.click(&clicked, event.modifiers(), cx);
            }))
    }

    fn colors(&self, index: usize, cx: &Context<Self>) -> Colors {
        let theme = Theme::get(cx);
        let on_selection = theme.surfaces.on_selection;
        match self.current().selected == Some(index) {
            true => Colors {
                text: on_selection,
                quiet: on_selection,
                mark: on_selection,
            },
            false => Colors {
                text: theme.surfaces.text,
                quiet: theme.surfaces.text_secondary,
                mark: theme.palette.accent,
            },
        }
    }

    /// Whether a row leaves room for an icon that it does not have.
    fn has_start_column(&self) -> bool {
        self.kind.checks_on_left() || self.current().has_ticks()
    }

    /// How wide a row must be to show everything.
    pub(super) fn row_width(&self, item: &Item, window: &Window) -> Pixels {
        let sizes = self.sizes();
        let width = |text: &Option<SharedString>, role| match text {
            Some(text) => text_width(text, role, window),
            None => px(0.),
        };
        let title = text_width(&item.title, TextRole::Row, window);
        let texts = title.max(width(&item.subtitle, TextRole::Caption));
        let ends = [&item.detail, &item.shortcut]
            .map(|text| width(text, TextRole::Shortcut) + GAP)
            .into_iter()
            .fold(px(0.), |sum, width| sum + width);
        let chevron = if item.opens_page {
            CHEVRON + GAP
        } else {
            px(0.)
        };
        let start = match item.icon {
            Some(ItemIcon::Program(_)) => sizes.title_after_tile,
            _ => sizes.title_after_icon,
        };
        start + texts + ends + chevron + sizes.row_padding
    }
}

fn start_of_row(
    start: Start,
    sizes: Sizes,
    colors: Colors,
    window: &Window,
    cx: &Context<Picker>,
) -> Div {
    let title_x = match start {
        Start::Icon(ItemIcon::Program(_)) => sizes.title_after_tile,
        _ => sizes.title_after_icon,
    };
    let icon = |icon: Icon, color| icon.view(ICON).text_color(color).into_any_element();
    let content = match start {
        Start::Nothing => return div().hidden(),
        Start::Space => None,
        Start::Check => Some(icon(Icon::Check, colors.text)),
        Start::Icon(ItemIcon::Icon(name)) => Some(icon(name, colors.quiet)),
        Start::Icon(ItemIcon::Program(tile)) => {
            Some(tile_deck(&[tile], TILE, None, cx).into_any_element())
        }
        Start::Tick(ticked) => Some(tick(ticked, colors, window).into_any_element()),
    };
    // The gap of the row is after it.
    let width = title_x - sizes.row_padding - GAP;
    div().flex().flex_none().w(width).children(content)
}

/// The tick has the place of the icon, which comes after it.
fn icon_after_tick(item: &Item, has_ticks: bool, colors: Colors) -> Option<Svg> {
    match item.icon {
        Some(ItemIcon::Icon(icon)) if has_ticks => Some(icon.view(ICON).text_color(colors.quiet)),
        _ => None,
    }
}

fn tick(ticked: bool, colors: Colors, window: &Window) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .size(TICK)
        .rounded(px(4.))
        .border(crate::hairline(window) * 2.)
        .border_color(colors.quiet)
        .children(ticked.then(|| Icon::Check.view(px(10.)).text_color(colors.text)))
}

fn texts(item: &Item, marks: Marks, colors: Colors) -> Div {
    let title = fading_text(item.title.clone()).marked(marks.title, colors.mark);
    let subtitle = item.subtitle.clone().map(|subtitle| {
        div()
            .text_role(TextRole::Caption)
            .text_color(colors.quiet)
            .child(fading_text(subtitle).marked(marks.subtitle, colors.mark))
    });
    div().flex_1().min_w_0().child(title).children(subtitle)
}

fn quiet(text: SharedString, colors: Colors) -> Div {
    div()
        .flex_none()
        .text_role(TextRole::Shortcut)
        .text_color(colors.quiet)
        .child(text)
}
