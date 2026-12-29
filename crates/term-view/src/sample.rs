//! A few lines of a terminal, to show the settings of the text while the user changes them.

use dinorex_ui::{CursorStyle, Settings, Theme};
use gpui::{App, Div, Hsla, ParentElement, Pixels, SharedString, Styled, div, px, relative, rgb};

use crate::fonts::Fonts;

/// The size of the text stops here: the lines must fit in a page.
const LARGEST: Pixels = px(24.0);

pub fn sample(cx: &App) -> Div {
    let settings = Settings::get(cx);
    let fonts = Fonts::new(settings, cx.text_system());
    let colors = &Theme::get(cx).terminal;
    let color = |color: u32| Hsla::from(rgb(color));
    let (text, ansi) = (color(colors.foreground), |index| color(colors.ansi[index]));
    let word = |words: &'static str, color: Hsla, bold: bool, italic: bool| {
        div()
            .font(fonts.of(bold, italic).clone())
            .text_color(color)
            // A space at the end of a text has no width of its own.
            .child(SharedString::from(words.replace(' ', "\u{a0}")))
    };
    let selected = word("selected", color(colors.selection_text), false, false);
    let line = || div().flex().whitespace_nowrap();
    div()
        .overflow_hidden()
        .rounded(px(8.0))
        .px(px(12.0))
        .py(px(9.0))
        .bg(color(colors.background))
        .text_size(settings.terminal_font_size.min(LARGEST))
        .line_height(relative(1.3 + settings.terminal_line_spacing))
        .child(line().children([
            word("~/dinorex ", ansi(2), true, false),
            word("main ", ansi(4), false, false),
            word("$ cargo test ", text, false, false),
            cursor(settings, color(colors.cursor)),
        ]))
        .child(line().children([
            word("regular ", text, false, false),
            word("bold ", text, true, false),
            word("italic ", text, false, true),
            word("both ", text, true, true),
            word("-> != >= ", ansi(5), false, false),
        ]))
        .child(line().children([
            word("error ", ansi(1), true, false),
            word("0O 1lI ", ansi(3), false, false),
            selected.bg(color(colors.selection)),
            word(" \u{e0b0} \u{f09b}", ansi(6), false, false),
        ]))
}

fn cursor(settings: &Settings, color: Hsla) -> Div {
    let cell = div().relative().w(relative(0.02)).min_w(px(8.0));
    let shape = div().absolute().bg(color).left_0();
    let thickness = settings.cursor_thickness;
    cell.child(match settings.cursor_style {
        CursorStyle::Block => shape.top(px(2.0)).bottom(px(2.0)).w_full(),
        CursorStyle::Bar => shape.top(px(2.0)).bottom(px(2.0)).w(thickness),
        CursorStyle::Underline => shape.bottom(px(2.0)).h(thickness).w_full(),
    })
}
