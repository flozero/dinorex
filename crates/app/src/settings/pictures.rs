//! Choices about the look of the window, each with a small picture of a window that has it.

use super::controls::change;
use dinorex_ui::settings::list::{Control, Setting};
use dinorex_ui::{
    ColorScheme, Density, Settings, TextRole, Theme, Themes, ToolbarPlacement, Typography,
};
use gpui::{App, Div, IntoElement, ParentElement, Pixels, Styled, div, prelude::*, px, relative};

const HEIGHT: Pixels = px(62.);

/// The settings that a picture shows better than a word.
const PICTURED: [&str; 4] = [
    "interface.appearance.scheme",
    "interface.appearance.style",
    "interface.toolbar.layout",
    "interface.panes.density",
];

pub fn has_pictures(setting: &Setting) -> bool {
    PICTURED.contains(&setting.name)
}

/// A card for each choice. A click takes it.
pub fn pictures(setting: &'static Setting, cx: &App) -> impl IntoElement + use<> {
    let theme = Theme::get(cx);
    let settings = Settings::get(cx);
    let now = setting.value(settings).unwrap_or_default();
    let choices = match setting.control {
        Control::Choices(choices) => choices,
        _ => &[],
    };
    let cards = choices.iter().map(|choice| {
        let mut with_it = settings.clone();
        // It is one of its choices.
        let _ = setting.set(&mut with_it, &choice.name.into());
        let edge = match now == choice.name {
            true => theme.palette.accent_solid,
            false => theme.surfaces.text.opacity(0.12),
        };
        let accent = theme.palette.accent_solid;
        div()
            .id(choice.name)
            .flex_1()
            .max_w(px(140.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .tab_index(0)
            .rounded(px(8.))
            .focus_visible(|card| card.bg(accent.opacity(0.25)))
            .on_click(move |_, _, cx| change(setting, choice.name, cx))
            .child(
                div()
                    .p(px(1.))
                    .rounded(px(8.))
                    .border_2()
                    .border_color(edge)
                    .child(picture(with_it, cx)),
            )
            .child(
                div()
                    .text_center()
                    .text_role(TextRole::Caption)
                    .child(choice.label),
            )
    });
    let cards: Vec<_> = cards.collect();
    div().flex().gap(px(10.)).pt(px(2.)).children(cards)
}

/// The window as these settings make it.
fn picture(settings: Settings, cx: &App) -> Div {
    let of = |scheme: ColorScheme| {
        let settings = Settings {
            color_scheme: scheme,
            ..settings.clone()
        };
        window(&settings, cx)
    };
    if settings.color_scheme != ColorScheme::Auto {
        return of(settings.color_scheme);
    }
    // Half of each.
    let half = |scheme: ColorScheme| div().w(relative(0.5)).overflow_hidden().child(of(scheme));
    div()
        .flex()
        .child(half(ColorScheme::Light))
        .child(half(ColorScheme::Dark))
}

fn window(settings: &Settings, cx: &App) -> Div {
    let theme = Theme::new(settings, cx.window_appearance(), Themes::get(cx));
    let surfaces = &theme.surfaces;
    let placement = settings.toolbar_placement;
    let (gap, radius) = match settings.density {
        Density::Comfortable => (px(4.), px(4.)),
        Density::Compact => (px(1.), px(0.)),
    };
    let line = |width: f32, color| {
        div()
            .h(px(3.))
            .w(relative(width))
            .rounded(px(1.5))
            .bg(color)
    };
    let pane = |is_first: bool| {
        let ansi = |index: usize| gpui::Hsla::from(gpui::rgb(theme.terminal.ansi[index]));
        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(3.))
            .p(px(4.))
            .rounded(radius)
            .border_1()
            .border_color(surfaces.pane_border)
            .bg(surfaces.pane.alpha(1.))
            .child(line(0.7, ansi(if is_first { 2 } else { 5 })))
            .child(line(0.45, ansi(4)))
    };
    let tab = |is_selected: bool| {
        div().rounded(px(3.)).bg(match is_selected {
            true => surfaces.text.opacity(0.35),
            false => surfaces.text.opacity(0.14),
        })
    };
    let tabs = match placement.is_sidebar() {
        true => div()
            .flex()
            .flex_col()
            .gap(px(3.))
            .w(relative(0.24))
            .children([
                tab(true).h(px(6.)),
                tab(false).h(px(6.)),
                tab(false).h(px(6.)),
            ]),
        false => div().flex().gap(px(3.)).h(px(6.)).children([
            tab(true).h_full().w(relative(0.3)),
            tab(false).h_full().w(relative(0.3)),
        ]),
    };
    let panes = div()
        .flex()
        .flex_1()
        .gap(gap)
        .children([pane(true), pane(false)]);
    let body = div()
        .h(HEIGHT)
        .flex()
        .gap(px(4.))
        .p(px(4.))
        .overflow_hidden()
        .rounded(px(5.))
        .border_1()
        .border_color(surfaces.window_rim)
        .bg(surfaces.window.alpha(1.));
    match placement {
        ToolbarPlacement::Above => body.flex_col().child(tabs).child(panes),
        ToolbarPlacement::Below => body.flex_col().child(panes).child(tabs),
        ToolbarPlacement::Left => body.child(tabs).child(panes),
        ToolbarPlacement::Right => body.child(panes).child(tabs),
    }
}
