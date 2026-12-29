//! Settings that are together: a card with a row for each one.

use crate::{InterfaceStyle, Settings, TextRole, Theme, Typography};
use gpui::{
    AnyElement, App, Div, IntoElement, ParentElement, RenderOnce, Styled, Window, div,
    prelude::FluentBuilder, px,
};

/// The title over a card, and the card.
pub fn card_section(title: impl IntoElement, card: Card) -> Div {
    let title = div()
        .px(px(10.))
        .text_role(TextRole::CardTitle)
        .child(title);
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
