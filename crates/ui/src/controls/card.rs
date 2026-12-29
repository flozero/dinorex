//! Settings that are together: a card with a row for each one.

use crate::{InterfaceStyle, Settings, TextRole, Theme, Typography};
use gpui::{
    AnyElement, App, Div, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window,
    div, prelude::FluentBuilder, px,
};

/// The title over a card, and the card.
pub fn card_section(title: impl Into<SharedString>, card: Card) -> Div {
    let title = div()
        .px(px(10.))
        .text_role(TextRole::CardTitle)
        .child(title.into());
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(title)
        .child(card)
}

/// It is as wide as its parent. There is a line between its children.
pub fn card() -> Card {
    Card { rows: Vec::new() }
}

#[derive(IntoElement)]
pub struct Card {
    rows: Vec<AnyElement>,
}

impl ParentElement for Card {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.rows.extend(elements);
    }
}

impl RenderOnce for Card {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let surfaces = &Theme::get(cx).surfaces;
        let (edge, line) = (surfaces.page_card_edge, surfaces.text.opacity(0.07));
        let rows = self.rows.into_iter().enumerate().map(|(index, row)| {
            let line = div().h(px(1.)).mx(px(10.)).bg(line);
            div().children((index > 0).then_some(line)).child(row)
        });
        let is_classic = Settings::get(cx).interface_style == InterfaceStyle::Classic;
        div()
            .flex()
            .flex_col()
            .map(|card| match is_classic {
                true => card.rounded(px(5.)).border_1().border_color(edge),
                false => card.rounded(px(12.)),
            })
            .bg(surfaces.page_card)
            .children(rows)
    }
}

/// A row of a card: the name of a setting, and its control on the right.
pub fn setting_row(title: impl Into<SharedString>) -> SettingRow {
    SettingRow {
        title: title.into(),
        about: None,
        control: None,
        below: None,
    }
}

#[derive(IntoElement)]
pub struct SettingRow {
    title: SharedString,
    about: Option<SharedString>,
    control: Option<AnyElement>,
    below: Option<AnyElement>,
}

impl SettingRow {
    /// A second line, smaller. Nothing for an empty text.
    pub fn about(mut self, about: impl Into<SharedString>) -> Self {
        self.about = Some(about.into()).filter(|about| !about.is_empty());
        self
    }

    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.control = Some(control.into_any_element());
        self
    }

    /// Something as wide as the row, under it.
    pub fn below(mut self, below: impl IntoElement) -> Self {
        self.below = Some(below.into_any_element());
        self
    }
}

impl RenderOnce for SettingRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let surfaces = &Theme::get(cx).surfaces;
        let about = self.about.map(|about| {
            div()
                .text_role(TextRole::Caption)
                .text_color(surfaces.text_secondary)
                .child(about)
        });
        let text = div()
            .flex_1()
            .min_w_0()
            .child(div().text_role(TextRole::Row).child(self.title))
            .children(about);
        let row = div()
            .flex()
            .items_center()
            .gap(px(16.))
            .min_h(px(38.))
            .py(px(6.))
            .child(text)
            .children(self.control.map(|control| div().flex_none().child(control)));
        let below = self.below.map(|below| div().pb(px(10.)).child(below));
        div()
            .px(px(10.))
            .text_color(surfaces.text)
            .child(row)
            .children(below)
    }
}
