//! The color of text: what the settings change in what a program asks for.
//!
//! Box drawings and Powerline symbols keep their color: they must meet the backgrounds beside them.

use dinorex_term::{Rgb, Style};
use dinorex_ui::color::{Seen, readable_hex};
use dinorex_ui::{BoldBright, Settings, Theme};

/// The least contrast of text, when the settings improve it.
const LEAST: f32 = 3.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ink {
    bold_is_bright: bool,
    improves: bool,
    /// The colors that text can have. Empty: any.
    only: Vec<(Seen, u32)>,
}

impl Ink {
    pub fn new(settings: &Settings, theme: &Theme) -> Self {
        let dark = theme.is_terminal_dark();
        let terminal = &theme.terminal;
        let mut only = Vec::new();
        if settings.force_theme_palette {
            let colors = terminal.ansi.iter().chain([&terminal.foreground]);
            only.extend(colors.map(|color| (Seen::new(*color), *color)));
        }
        Ink {
            bold_is_bright: match settings.bold_bright {
                BoldBright::Off => false,
                BoldBright::Always => true,
                BoldBright::LightThemes => !dark,
                BoldBright::DarkThemes => dark,
            },
            // The nearest color of a theme can be hard to read too.
            improves: settings.improve_contrast || settings.force_theme_palette,
            only,
        }
    }

    /// `background` is the one of the terminal, for text without its own.
    pub fn of(&self, style: &Style, background: Rgb) -> Rgb {
        let asked = style.bright.filter(|_| self.bold_is_bright);
        let asked = asked.unwrap_or(style.foreground);
        let behind = style.background.unwrap_or(background);
        // Hidden on purpose, or a drawing made of colored cells.
        if asked == behind {
            return asked;
        }
        let mut color = hex(asked);
        if !self.only.is_empty() {
            let wanted = Seen::new(color);
            let distance = |known: &&(Seen, u32)| known.0.distance(wanted);
            let nearest = self
                .only
                .iter()
                .min_by(|one, other| distance(one).total_cmp(&distance(other)));
            color = nearest.map_or(color, |(_, color)| *color);
        }
        if self.improves {
            color = readable_hex(color, hex(behind), LEAST);
        }
        rgb(color)
    }
}

fn hex(color: Rgb) -> u32 {
    u32::from(color.r) << 16 | u32::from(color.g) << 8 | u32::from(color.b)
}

fn rgb(color: u32) -> Rgb {
    let [_, r, g, b] = color.to_be_bytes();
    Rgb { r, g, b }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dinorex_term::Underline;
    use dinorex_ui::Themes;
    use dinorex_ui::color::{contrast, hue};
    use gpui::WindowAppearance;

    fn ink(settings: Settings) -> Ink {
        let theme = Theme::new(&settings, WindowAppearance::Dark, &Themes::default());
        Ink::new(&settings, &theme)
    }

    fn plain() -> Settings {
        Settings {
            improve_contrast: false,
            ..Settings::default()
        }
    }

    fn style(foreground: u32) -> Style {
        Style {
            foreground: rgb(foreground),
            bright: None,
            background: None,
            bold: false,
            italic: false,
            faint: false,
            blink: false,
            strikethrough: false,
            overline: false,
            underline: Underline::None,
            underline_color: None,
        }
    }

    const BLACK: u32 = 0x000000;

    fn of(settings: Settings, style: &Style) -> u32 {
        hex(ink(settings).of(style, rgb(BLACK)))
    }

    #[test]
    fn only_text_that_is_hard_to_read_changes() {
        assert_eq!(of(Settings::default(), &style(0xe06c75)), 0xe06c75);
        assert_eq!(of(plain(), &style(0x000080)), 0x000080);
        let changed = of(Settings::default(), &style(0x000080));
        assert!(contrast(hue(changed), hue(BLACK)) >= 2.95);
        assert!((hue(changed).h - hue(0x000080).h).abs() < 0.01);
        // The background of the text counts, not the one of the terminal.
        let mut on_white = style(0x000080);
        on_white.background = Some(rgb(0xffffff));
        assert_eq!(of(Settings::default(), &on_white), 0x000080);
        // Hidden on purpose.
        assert_eq!(of(Settings::default(), &style(BLACK)), BLACK);
    }

    #[test]
    fn bold_is_bright_only_when_asked() {
        let mut bold = style(0xaa0000);
        bold.bright = Some(rgb(0xff5555));
        assert_eq!(of(plain(), &bold), 0xaa0000);
        let with = |bold_bright| Settings {
            bold_bright,
            ..plain()
        };
        assert_eq!(of(with(BoldBright::Always), &bold), 0xff5555);
        assert_eq!(of(with(BoldBright::DarkThemes), &bold), 0xff5555);
        assert_eq!(of(with(BoldBright::LightThemes), &bold), 0xaa0000);
    }

    #[test]
    fn a_forced_palette_takes_the_nearest_color() {
        let settings = Settings {
            force_theme_palette: true,
            ..plain()
        };
        let theme = Theme::new(&settings, WindowAppearance::Dark, &Themes::default());
        let red = theme.terminal.ansi[1];
        assert_eq!(of(settings.clone(), &style(red)), red);
        assert_eq!(of(settings, &style(red + 0x000302)), red);
    }
}
