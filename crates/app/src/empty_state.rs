//! What the workspace shows when no session is open.

use dinorex_ui::{Icon, TextRole, Theme, Typography};
use gpui::{App, Div, ParentElement, Styled, div, px};

pub fn empty_state(cx: &App) -> Div {
    let palette = &Theme::get(cx).palette;
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .child(
            Icon::Terminal
                .view(px(28.))
                .text_color(palette.content_tertiary),
        )
        .child(
            div()
                .mt(px(12.))
                .text_role(TextRole::Title)
                .text_color(palette.content)
                .child("No session"),
        )
        .child(
            div()
                .mt(px(4.))
                .text_role(TextRole::Row)
                .text_color(palette.content_secondary)
                .child("dinorex cannot connect to the Rex server yet."),
        )
}
