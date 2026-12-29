//! The colors of the interface and of the terminals, for dark and light.
//!
//! [`Theme`] is a global that every view reads. It is worked out again when the settings, the
//! system or the files of themes change:
//!
//! 1. [`crate::themes`] gives the terminal colors that the settings name.
//! 2. [`Palette`] derives the colors of the interface from them.
//! 3. [`Surfaces`] gives its color to each part of the window. Without "tint with theme" the
//!    window stays grey, and only the panes take the colors of the theme.

mod palette;
mod surfaces;

pub use palette::Palette;
pub use surfaces::Surfaces;

use crate::color::{hue, is_dark, readable};
use crate::themes::Themes;
use crate::{ColorScheme, InterfaceStyle, Settings, TerminalColors};
use gpui::{App, Global, Hsla, WindowAppearance, hsla};

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// Whether the window is dark.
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

    pub fn new(settings: &Settings, system: WindowAppearance, themes: &Themes) -> Self {
        let wants_dark = match settings.color_scheme {
            ColorScheme::Light => false,
            ColorScheme::Dark => true,
            ColorScheme::Auto => matches!(
                system,
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        };
        let terminal = themes.chosen(settings, wants_dark);
        let own = Palette::new(&terminal);
        let is_dark_theme = is_dark(own.surface);
        let tinted = settings.tint_with_theme;
        // The theme of the system decides for the window too.
        let dark = match tinted || settings.follow_omarchy {
            true => is_dark_theme,
            false => wants_dark,
        };
        let neutral = Palette::new(TerminalColors::default_for(dark));
        let palette = match tinted {
            true => own,
            // The panes have the greys of the theme, and the window has its usual accent.
            false => Palette {
                accent: readable(neutral.accent, own.surface, 4.5),
                accent_solid: neutral.accent_solid,
                accent_on_solid: neutral.accent_on_solid,
                ..own
            },
        };
        let mut surfaces = match (dark, tinted) {
            (true, true) => Surfaces::dark(&palette),
            (false, true) => Surfaces {
                // The usual white has no tint.
                page_side: palette.canvas.blend(palette.content.opacity(0.05)),
                ..Surfaces::light(&palette)
            },
            (true, false) => Surfaces::dark_neutral(&neutral).with_pane(palette.surface),
            (false, false) => Surfaces::light(&neutral).with_pane(palette.surface),
        };
        if settings.interface_style == InterfaceStyle::Classic {
            surfaces = surfaces.flat();
        }
        Self {
            dark,
            palette,
            surfaces: surfaces.transparent(settings.window_transparency),
            terminal,
        }
    }

    /// Whether programs draw on a dark background. It can differ from the window.
    pub fn is_terminal_dark(&self) -> bool {
        is_dark(hue(self.terminal.background))
    }
}

/// The shade under popups and windows.
pub(crate) fn shade(alpha: f32) -> Hsla {
    hsla(0., 0., 0., alpha)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::contrast;

    fn theme(settings: Settings, system: WindowAppearance) -> Theme {
        Theme::new(&settings, system, &Themes::default())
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

    /// With every theme, tinted or not.
    #[test]
    fn text_is_readable_with_every_theme() {
        for file in Themes::default().iter() {
            for tint_with_theme in [false, true] {
                let settings = Settings {
                    tint_with_theme,
                    light_theme: file.name.clone(),
                    dark_theme: file.name.clone(),
                    ..Default::default()
                };
                let Theme {
                    surfaces, palette, ..
                } = theme(settings, WindowAppearance::Dark);
                let least = |what: &str, text: Hsla, behind: Hsla, ratio: f32| {
                    let found = contrast(behind.blend(text), behind);
                    let name = &file.name;
                    assert!(found >= ratio - 0.01, "{name}, {what}: {found}");
                };
                least("selection", surfaces.on_selection, surfaces.selection, 4.5);
                least("button", palette.accent_on_solid, palette.accent_solid, 4.5);
                least("accent", palette.accent, palette.surface, 4.5);
                // It is never easier to read than the text itself.
                let most = contrast(palette.content, palette.surface).min(4.5);
                least("second", palette.content_secondary, palette.surface, most);
                least("error", palette.danger, palette.surface, 4.5);
                // Some themes chose quieter text than that themselves.
                least("popup", surfaces.text, surfaces.popup, 4.);
            }
        }
    }

    /// The derived colors of the default themes, beside the ones measured on the Mac app.
    #[test]
    fn the_controls_of_a_light_window_show_with_a_dark_theme() {
        let settings = Settings {
            light_theme: "Nord".into(),
            ..Settings::default()
        };
        let theme = theme(settings, WindowAppearance::Light);
        assert!(!theme.dark && theme.is_terminal_dark());
        assert!(contrast(theme.palette.accent_solid, theme.surfaces.page) > 3.);
    }

    #[test]
    fn the_default_themes_are_the_ones_of_the_mac_app() {
        // The parts are the ones of 41 themes: a single one can be a little beside them.
        let near = |ours: Hsla, theirs: u32| {
            let (ours, theirs) = (ours.to_rgb(), hue(theirs).to_rgb());
            let parts = [ours.r - theirs.r, ours.g - theirs.g, ours.b - theirs.b];
            let most = parts.iter().fold(0_f32, |most, part| most.max(part.abs()));
            assert!(most * 255. < 11., "{ours:?} and {theirs:?}");
        };
        let dark = Palette::new(&TerminalColors::DARK);
        near(dark.canvas, 0x0a0d12);
        near(dark.surface_subtle, 0x131519);
        near(dark.surface_raised, 0x1e2023);
        near(dark.stroke, 0x424549);
        near(dark.stroke_subtle, 0x2e3135);
        near(dark.content_secondary, 0x82878c);
        near(dark.content_tertiary, 0x666a6f);
        near(dark.accent, 0x3485fa);
        let light = Palette::new(&TerminalColors::LIGHT);
        near(light.canvas, 0xf9f9f9);
        near(light.surface_subtle, 0xeceef2);
        near(light.stroke, 0xd1d2d5);
        near(light.stroke_subtle, 0xe7e9eb);
        near(light.content_secondary, 0x696d71);
        near(light.content_tertiary, 0x878a8e);
        near(light.accent, 0x0667d8);
    }
}
