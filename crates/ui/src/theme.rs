//! The colors of the interface, for dark and light.

use crate::{ColorScheme, Settings, TerminalColors};
use gpui::{App, Global, Hsla, WindowAppearance, black, hsla, rgb, transparent_black, white};

/// The colors a theme chooses.
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    /// Window background.
    pub canvas: Hsla,
    /// Window background while another window is active.
    pub surface_subtle: Hsla,
    /// Popups and the selected tab.
    pub surface_raised: Hsla,
    /// Focused pane and terminal.
    pub surface: Hsla,
    pub stroke: Hsla,
    pub stroke_subtle: Hsla,
    pub content: Hsla,
    pub content_secondary: Hsla,
    pub content_tertiary: Hsla,
    pub accent: Hsla,
    pub accent_solid: Hsla,
    pub accent_on_solid: Hsla,
    pub danger: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub info: Hsla,
}

/// The colors of each part of the window, worked out from the palette.
#[derive(Clone, Debug, PartialEq)]
pub struct Surfaces {
    /// Text and icons of the bar, the sidebar and the popups. Panes use the palette.
    pub text: Hsla,
    pub text_secondary: Hsla,
    pub text_tertiary: Hsla,
    pub bar_icon: Hsla,
    pub window: Hsla,
    /// The light line inside the window's edge, and its brighter top.
    pub window_rim: Hsla,
    pub window_rim_top: Hsla,
    pub tab_track: Hsla,
    pub tab_selected: Hsla,
    pub tab_selected_border: Hsla,
    pub tab_hover: Hsla,
    pub tab_divider: Hsla,
    /// A round button under the pointer, and while what it opens is open.
    pub button_hover: Hsla,
    pub button_active: Hsla,
    pub pane: Hsla,
    pub pane_border: Hsla,
    /// Before `Settings::inactive_surface_opacity`.
    pub pane_inactive: Hsla,
    pub pane_inactive_border: Hsla,
    pub popup: Hsla,
    pub popup_field: Hsla,
    /// What an empty field says.
    pub placeholder: Hsla,
    /// Behind the name of a page, in the field of a picker.
    pub popup_chip: Hsla,
    pub popup_divider: Hsla,
    /// The card that asks a question, and its thin edge.
    pub card: Hsla,
    pub card_edge: Hsla,
    pub notice: Hsla,
    pub notice_edge: Hsla,
    /// The selected row of a popup.
    pub selection: Hsla,
    pub on_selection: Hsla,
    pub find_bar: Hsla,
    pub find_bar_edge: Hsla,
    /// The match that the find bar is on, and its text.
    pub match_current: Hsla,
    pub on_match_current: Hsla,
    /// The other matches.
    pub match_other: Hsla,
    pub match_other_edge: Hsla,
    /// What the next keys do, after the first ones of a sequence.
    pub hint: Hsla,
    pub hint_edge: Hsla,
    /// The same for a mode.
    pub mode_hint: Hsla,
    pub mode_hint_edge: Hsla,
    /// The chip of a mode that takes the keys, such as copy mode.
    pub key_mode: Hsla,
    pub on_key_mode: Hsla,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub dark: bool,
    pub palette: Palette,
    pub surfaces: Surfaces,
    pub terminal: TerminalColors,
}

impl Global for Theme {}

impl Theme {
    pub fn get(cx: &App) -> &Self {
        cx.global::<Self>()
    }

    pub fn new(settings: &Settings, system: WindowAppearance) -> Self {
        let dark = match settings.color_scheme {
            ColorScheme::Light => false,
            ColorScheme::Dark => true,
            ColorScheme::Auto => matches!(
                system,
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        };
        let palette = if dark {
            Palette::dark()
        } else {
            Palette::light()
        };
        let surfaces = match (dark, settings.tint_with_theme) {
            (true, true) => Surfaces::dark(&palette),
            (true, false) => Surfaces::dark_neutral(&palette),
            (false, _) => Surfaces::light(&palette),
        };
        let terminal = if dark {
            TerminalColors::DARK
        } else {
            TerminalColors::LIGHT
        };
        Self {
            dark,
            palette,
            surfaces,
            terminal,
        }
    }
}

fn hex(value: u32) -> Hsla {
    rgb(value).into()
}

fn light_line(alpha: f32) -> Hsla {
    white().opacity(alpha)
}

fn dark_line(alpha: f32) -> Hsla {
    black().opacity(alpha)
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            canvas: hex(0x0a0d12),
            surface_subtle: hex(0x131519),
            surface_raised: hex(0x1e2023),
            surface: hex(0x0d1117),
            stroke: hex(0x424549),
            stroke_subtle: hex(0x2e3135),
            content: hex(0xe6edf3),
            content_secondary: hex(0x82878c),
            content_tertiary: hex(0x666a6f),
            accent: hex(0x3485fa),
            accent_solid: hex(0x2f81f7),
            accent_on_solid: hex(0x0d1117),
            danger: hex(0xff7b72),
            success: hex(0x3fb950),
            warning: hex(0xd29922),
            info: hex(0x58a6ff),
        }
    }

    pub fn light() -> Self {
        Self {
            canvas: hex(0xf9f9f9),
            surface_subtle: hex(0xeceef2),
            surface_raised: hex(0xffffff),
            surface: hex(0xffffff),
            stroke: hex(0xd1d2d5),
            stroke_subtle: hex(0xe7e9eb),
            content: hex(0x1f2328),
            content_secondary: hex(0x696d71),
            content_tertiary: hex(0x878a8e),
            accent: hex(0x0667d8),
            accent_solid: hex(0x0969da),
            accent_on_solid: white(),
            danger: hex(0xcf222e),
            success: hex(0x116329),
            warning: hex(0x9d5c00),
            info: hex(0x0969da),
        }
    }
}

impl Surfaces {
    fn dark(palette: &Palette) -> Self {
        let selection = darkened(palette.accent_solid, 0.78);
        Self {
            text: palette.content,
            text_secondary: palette.content_secondary,
            text_tertiary: palette.content_tertiary,
            bar_icon: palette.content_secondary,
            window: palette.canvas,
            window_rim: light_line(0.2),
            window_rim_top: light_line(0.1),
            tab_track: palette.surface_raised,
            tab_selected: light_line(0.05),
            tab_selected_border: light_line(0.12),
            tab_hover: light_line(0.05),
            tab_divider: light_line(0.18),
            button_hover: palette.content.opacity(0.08),
            button_active: palette.content.opacity(0.1),
            pane: palette.surface,
            pane_border: light_line(0.1),
            pane_inactive: transparent_black(),
            pane_inactive_border: light_line(0.07),
            popup: palette.surface_raised,
            popup_field: palette.content.opacity(0.05),
            placeholder: palette.content.opacity(0.5),
            popup_chip: palette.accent.opacity(0.35),
            popup_divider: palette.stroke_subtle,
            card: palette.surface_raised,
            card_edge: palette.stroke,
            notice: palette.surface_raised,
            notice_edge: palette.stroke,
            selection,
            on_selection: most_readable(selection, [palette.accent_on_solid, white()]),
            find_bar: palette.surface,
            find_bar_edge: light_line(0.2),
            match_current: hex(0xe4dc1c),
            on_match_current: hex(0x0d1117),
            match_other: palette.content.opacity(0.14),
            match_other_edge: palette.content.opacity(0.4),
            hint: palette.surface_raised,
            hint_edge: palette.stroke,
            mode_hint: palette.surface,
            mode_hint_edge: palette.stroke,
            key_mode: hex(0x1a335d),
            on_key_mode: palette.content,
        }
    }

    /// Greys of the Mac app when the theme does not tint the window.
    fn dark_neutral(palette: &Palette) -> Self {
        Self {
            text: hex(0xe7e6e4),
            text_secondary: hex(0xa6a5a2),
            text_tertiary: hex(0x858481),
            bar_icon: hex(0xc5c5c3),
            window: hex(0x2b2b29),
            window_rim: transparent_black(),
            tab_track: hex(0x363634),
            tab_selected: hex(0x474843),
            tab_selected_border: hex(0x60615c),
            button_active: hex(0x3b3c39),
            pane: hex(0x0d1116),
            pane_border: hex(0x3a3a3a),
            // #1c1e1f on the screen, at 70% over the window.
            pane_inactive: hex(0x16181b),
            pane_inactive_border: hex(0x3a3a3a),
            popup: hex(0x2b2b29),
            popup_field: hex(0x323230),
            placeholder: hex(0xa6a5a2),
            popup_chip: hex(0x456486),
            popup_divider: light_line(0.08),
            card: hex(0x464644),
            card_edge: hex(0x6a6a68),
            notice: hex(0x212121),
            notice_edge: hex(0x4c4c4c),
            selection: hex(0x1359bc),
            on_selection: white(),
            hint: hex(0x292d34),
            hint_edge: hex(0x585d65),
            mode_hint: hex(0x0f151b),
            mode_hint_edge: hex(0x2d3a4c),
            ..Self::dark(palette)
        }
    }

    fn light(palette: &Palette) -> Self {
        Self {
            text: palette.content,
            text_secondary: palette.content_secondary,
            text_tertiary: palette.content_tertiary,
            bar_icon: palette.content_secondary,
            window: palette.canvas,
            window_rim: dark_line(0.1),
            window_rim_top: transparent_black(),
            tab_track: palette.content.opacity(0.05),
            tab_selected: palette.surface_raised,
            tab_selected_border: palette.content.opacity(0.1),
            tab_hover: palette.content_secondary.opacity(0.06),
            tab_divider: dark_line(0.135),
            button_hover: palette.content.opacity(0.08),
            button_active: palette.content.opacity(0.1),
            pane: palette.surface,
            pane_border: palette.stroke.opacity(0.7),
            pane_inactive: transparent_black(),
            pane_inactive_border: palette.stroke.opacity(0.5),
            popup: palette.surface_raised,
            popup_field: palette.content.opacity(0.05),
            placeholder: palette.content.opacity(0.5),
            popup_chip: palette.accent.opacity(0.18),
            popup_divider: palette.stroke_subtle,
            card: hex(0xf5f7f6),
            card_edge: dark_line(0.14),
            notice: hex(0xfbfaf8),
            notice_edge: dark_line(0.14),
            selection: palette.accent_solid,
            on_selection: palette.accent_on_solid,
            find_bar: palette.surface,
            find_bar_edge: dark_line(0.18),
            match_current: hex(0xffe63d),
            on_match_current: palette.content,
            match_other: palette.content.opacity(0.08),
            match_other_edge: palette.content.opacity(0.3),
            hint: palette.surface_raised,
            hint_edge: dark_line(0.14),
            mode_hint: palette.surface_raised,
            mode_hint_edge: dark_line(0.14),
            key_mode: hex(0xd6e6fb),
            on_key_mode: palette.accent,
        }
    }
}

/// Multiplies the red, green and blue of a color.
fn darkened(color: Hsla, factor: f32) -> Hsla {
    let mut color = color.to_rgb();
    color.r *= factor;
    color.g *= factor;
    color.b *= factor;
    color.into()
}

fn most_readable(background: Hsla, candidates: [Hsla; 2]) -> Hsla {
    let [first, second] = candidates;
    if contrast(background, first) >= contrast(background, second) {
        first
    } else {
        second
    }
}

/// WCAG contrast ratio, from 1 to 21.
fn contrast(a: Hsla, b: Hsla) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn luminance(color: Hsla) -> f32 {
    let linear = |channel: f32| {
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    let color = color.to_rgb();
    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
}

/// The shade under popups and windows.
pub(crate) fn shade(alpha: f32) -> Hsla {
    hsla(0., 0., 0., alpha)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme(settings: Settings, system: WindowAppearance) -> Theme {
        Theme::new(&settings, system)
    }

    #[test]
    fn the_system_decides_only_when_the_setting_is_auto() {
        assert!(theme(Settings::default(), WindowAppearance::Dark).dark);
        assert!(!theme(Settings::default(), WindowAppearance::Light).dark);
        let light = Settings {
            color_scheme: ColorScheme::Light,
            ..Default::default()
        };
        assert!(!theme(light, WindowAppearance::Dark).dark);
    }

    #[test]
    fn text_on_the_selection_is_readable() {
        for tint_with_theme in [false, true] {
            for system in [WindowAppearance::Dark, WindowAppearance::Light] {
                let settings = Settings {
                    tint_with_theme,
                    ..Default::default()
                };
                let surfaces = theme(settings, system).surfaces;
                let ratio = contrast(surfaces.selection, surfaces.on_selection);
                assert!(ratio >= 4.5, "{system:?}, tint {tint_with_theme}: {ratio}");
            }
        }
    }

    #[test]
    fn contrast_goes_from_1_to_21() {
        assert!((contrast(black(), white()) - 21.).abs() < 0.01);
        assert!((contrast(white(), white()) - 1.).abs() < 0.01);
    }
}
