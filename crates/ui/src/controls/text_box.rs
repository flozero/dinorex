//! Fields with a frame around the text.

use super::focus_ring;
use crate::{Icon, TextRole, Theme, Typography, text_field};
use gpui::{
    App, Entity, Focusable, InteractiveElement, IntoElement, ParentElement, Pixels,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_base::input::InputState;

/// One line of text. The text is an `InputState`, that tells what the user types.
pub fn text_box(
    state: &Entity<InputState>,
    width: Pixels,
    window: &Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let is_focused = state.focus_handle(cx).is_focused(window);
    let input = text_field(state, cx);
    let theme = Theme::get(cx);
    div()
        .flex()
        .items_center()
        .w(width)
        .h(px(22.))
        .px(px(6.))
        .rounded(px(5.))
        .bg(theme.surfaces.page_field)
        .border_1()
        .border_color(theme.surfaces.text.opacity(0.15))
        .text_role(TextRole::CardText)
        .when(is_focused, |field| field.shadow(focus_ring(cx)))
        .child(input)
}

/// A search field, with a button to empty it.
pub fn search_box(
    state: &Entity<InputState>,
    width: Pixels,
    window: &Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let is_focused = state.focus_handle(cx).is_focused(window);
    let is_empty = state.read(cx).value().is_empty();
    let input = text_field(state, cx);
    let theme = Theme::get(cx);
    let quiet = theme.surfaces.text_secondary;
    let clear = (!is_empty).then(|| {
        let state = state.clone();
        div()
            .id("clear")
            .child(Icon::ClearText.view(px(14.)).text_color(quiet))
            .on_click(move |_, window, cx| {
                state.update(cx, |state, cx| state.set_value("", window, cx));
            })
    });
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .w(width)
        .h(px(28.))
        .px(px(9.))
        .rounded(px(14.))
        .bg(theme.surfaces.text.opacity(0.07))
        .text_role(TextRole::Row)
        .when(is_focused, |field| field.shadow(focus_ring(cx)))
        .child(Icon::Search.view(px(14.)).text_color(quiet))
        .child(div().flex_1().min_w_0().child(input))
        .children(clear)
}
