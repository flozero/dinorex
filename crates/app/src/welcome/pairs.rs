//! The themes of the onboarding: each one has a light and a dark half, so that the window can
//! follow the desktop.

use crate::settings::theme_preview;
use dinorex_ui::themes::{DEFAULT_DARK, DEFAULT_LIGHT};
use dinorex_ui::{Settings, TextRole, Theme, Themes, Typography, update_settings};
use gpui::{App, Div, IntoElement, Pixels, div, prelude::*, px};

/// A name, the theme for light and the theme for dark.
type Pair = (&'static str, &'static str, &'static str);

const PAIRS: [Pair; 8] = [
    ("Default", DEFAULT_LIGHT, DEFAULT_DARK),
    ("Catppuccin", "Catppuccin Latte", "Catppuccin Mocha"),
    ("Everforest", "Everforest Light", "Everforest Dark"),
    ("Flexoki", "Flexoki Light", "Flexoki Dark"),
    ("Gruvbox", "Gruvbox Light", "Gruvbox Dark"),
    ("Rosé Pine", "Rosé Pine Dawn", "Rosé Pine"),
    ("Solarized", "Solarized Light", "Solarized Dark"),
    ("Tokyo Night", "Tokyo Night Day", "Tokyo Night"),
];

const HEIGHT: Pixels = px(46.);
const GAP: Pixels = px(8.);

pub fn grid(cx: &App) -> Div {
    let rows = PAIRS.chunks(4).map(|row| {
        let samples = row.iter().map(|pair| sample(*pair, cx));
        div().flex().gap(GAP).children(samples)
    });
    div().flex().flex_col().gap(GAP).children(rows)
}

fn sample((name, light, dark): Pair, cx: &App) -> impl IntoElement + use<> {
    let settings = Settings::get(cx);
    let is_chosen = settings.light_theme == light && settings.dark_theme == dark;
    let theme = Theme::get(cx);
    let (edge, text) = match is_chosen {
        true => (theme.palette.accent_solid, theme.palette.content),
        false => (
            theme.palette.content_tertiary.opacity(0.4),
            theme.palette.content_secondary,
        ),
    };
    let half = |name: &str| {
        let theme = Themes::get(cx).find(name)?;
        let half = theme_preview(&theme.colors);
        Some(half.flex_1().min_w_0().h(HEIGHT).rounded(px(0.)))
    };
    let halves = div()
        .flex()
        .rounded(px(6.))
        .overflow_hidden()
        .children(half(light))
        .children(half(dark));
    div()
        .id(name)
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(px(4.))
        .cursor_pointer()
        .on_click(move |_, _, cx| {
            update_settings(cx, |settings| {
                settings.light_theme = light.into();
                settings.dark_theme = dark.into();
            })
        })
        .child(
            div()
                .p(px(2.))
                .rounded(px(9.))
                .border_1()
                .border_color(edge)
                .child(halves),
        )
        .child(
            div()
                .text_center()
                .text_role(TextRole::Caption)
                .text_color(text)
                .child(name),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn every_pair_has_a_light_and_a_dark_theme(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            dinorex_ui::init(Settings::default(), cx);
            for (name, light, dark) in PAIRS {
                let is_dark = |theme| Themes::get(cx).find(theme).map(|theme| theme.is_dark());
                assert_eq!(is_dark(light), Some(false), "{name}");
                assert_eq!(is_dark(dark), Some(true), "{name}");
            }
        });
    }
}
