//! Where a release would put things, on the screen.

use dinorex_ui::Theme;
use gpui::{App, Div, Pixels, div, prelude::*, px};

/// How thick the line between two tabs is.
pub const LINE: Pixels = px(2.);

/// Over what would receive or make room.
pub fn drop_area(cx: &App) -> Div {
    let accent = Theme::get(cx).palette.accent;
    div()
        .absolute()
        .bg(accent.opacity(0.18))
        .border_1()
        .border_color(accent.opacity(0.7))
}

/// Between two tabs.
pub fn drop_line(cx: &App) -> Div {
    div()
        .absolute()
        .rounded(LINE / 2.)
        .bg(Theme::get(cx).palette.accent)
}
