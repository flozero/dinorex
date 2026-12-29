//! A key or a shortcut, drawn as a key.

use crate::{TextRole, Theme, Typography};
use gpui::{App, Div, ParentElement, SharedString, Styled, div, px};

/// `keys` is what the key says, such as "Ctrl+Shift+T". A whole shortcut fits on one key.
pub fn keycap(keys: impl Into<SharedString>, cx: &App) -> Div {
    let theme = Theme::get(cx);
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(18.))
        .min_w(px(20.))
        .px(px(5.))
        .rounded(px(4.5))
        .border_1()
        .border_color(theme.palette.stroke)
        .text_role(TextRole::Keycap)
        .text_color(theme.surfaces.text_secondary)
        .child(keys.into())
}
