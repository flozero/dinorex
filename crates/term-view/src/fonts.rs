//! The fonts of terminal text, from the settings.
//!
//! A family that is not installed never leaves text without a shape: the terminal font becomes
//! the one of dinorex, and the bold and italic ones become the terminal font.

use dinorex_ui::{ICON_FONT, Settings};
use gpui::{Font, FontFallbacks, FontFeatures, FontStyle, FontWeight, SharedString, TextSystem};
use std::sync::Arc;

use crate::cell::Spacing;

/// Comes with dinorex.
const BUNDLED: &str = "JetBrains Mono";
/// Where the characters come from that no font of the user has.
const FALLBACKS: [&str; 3] = [BUNDLED, ICON_FONT, "Noto Color Emoji"];

#[derive(Clone, Debug, PartialEq)]
pub struct Fonts {
    /// Regular, bold, italic, then bold and italic.
    faces: [Font; 4],
    pub spacing: Spacing,
}

impl Fonts {
    pub fn new(settings: &Settings, text: &TextSystem) -> Self {
        let main = family(settings, text);
        let given = |family: &SharedString| match is_installed(family, text) {
            true => family.clone(),
            false => main.clone(),
        };
        let users = settings.terminal_fallback_fonts.split(',').map(str::trim);
        let users = users.filter(|family| !family.is_empty());
        let fallbacks = users.chain(FALLBACKS).map(str::to_owned).collect();
        let fallbacks = FontFallbacks::from_fonts(fallbacks);
        let styles = settings.terminal_font_styles;
        let face = |family: &SharedString, bold: bool, italic: bool| {
            let (bold, italic) = (bold && styles.bold(), italic && styles.italic());
            let weight = settings.terminal_font_weight;
            let weight = if bold { weight.max(700.0) } else { weight };
            Font {
                family: family.clone(),
                features: features(settings, weight),
                fallbacks: Some(fallbacks.clone()),
                weight: FontWeight(weight),
                style: match italic {
                    true => FontStyle::Italic,
                    false => FontStyle::Normal,
                },
            }
        };
        Fonts {
            faces: [
                face(&main, false, false),
                face(&given(&settings.terminal_bold_font), true, false),
                face(&given(&settings.terminal_italic_font), false, true),
                face(&given(&settings.terminal_bold_italic_font), true, true),
            ],
            spacing: Spacing {
                letters: settings.terminal_letter_spacing,
                lines: settings.terminal_line_spacing,
            },
        }
    }

    pub fn of(&self, bold: bool, italic: bool) -> &Font {
        &self.faces[usize::from(bold) + usize::from(italic) * 2]
    }
}

/// The terminal font, or ours when it is not installed.
pub fn family(settings: &Settings, text: &TextSystem) -> SharedString {
    match is_installed(&settings.terminal_font, text) {
        true => settings.terminal_font.clone(),
        false => BUNDLED.into(),
    }
}

fn is_installed(family: &SharedString, text: &TextSystem) -> bool {
    !family.is_empty() && text.has_family(family)
}

/// What the settings ask of the shaping. A word that is not a feature is skipped.
///
/// `ss01` and `+ss01` turn a feature on, `-calt` turns it off, `cv02 = 3` picks a variant. An axis
/// of a variable font starts with `@`: `@slnt = -8`.
fn features(settings: &Settings, weight: f32) -> FontFeatures {
    let mut all = vec![("@wght".to_owned(), weight.to_bits())];
    if !settings.terminal_ligatures {
        let off = ["calt", "liga", "clig", "dlig"];
        all.extend(off.map(|name| (name.to_owned(), 0)));
    }
    let words = settings.terminal_font_features.split(',');
    all.extend(words.filter_map(feature));
    FontFeatures(Arc::new(all))
}

fn feature(word: &str) -> Option<(String, u32)> {
    let (name, value) = match word.split_once('=') {
        Some((name, value)) => (name.trim(), Some(value.trim())),
        None => (word.trim(), None),
    };
    let is_tag = |tag: &str| tag.len() == 4 && tag.is_ascii();
    if let Some(axis) = name.strip_prefix('@') {
        let value: f32 = value?.parse().ok()?;
        return is_tag(axis).then(|| (name.to_owned(), value.to_bits()));
    }
    let (name, on) = match name.strip_prefix('-') {
        Some(name) => (name, 0),
        None => (name.trim_start_matches('+'), 1),
    };
    let value = value.map_or(Some(on), |value| value.parse().ok())?;
    is_tag(name).then(|| (name.to_owned(), value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dinorex_ui::FontStyles;
    use gpui::TestAppContext;

    #[test]
    fn features_are_read_as_people_write_them() {
        let read = |word: &str| feature(word).map(|(name, value)| format!("{name}={value}"));
        assert_eq!(read(" ss01").as_deref(), Some("ss01=1"));
        assert_eq!(read("+zero").as_deref(), Some("zero=1"));
        assert_eq!(read("-calt").as_deref(), Some("calt=0"));
        assert_eq!(read("cv02 = 3").as_deref(), Some("cv02=3"));
        let slant = Some(("@slnt".to_owned(), (-8_f32).to_bits()));
        assert_eq!(feature("@slnt = -8"), slant);
        for wrong in ["", "ligatures", "cv02 = many", "@slnt", "=1"] {
            assert_eq!(read(wrong), None, "{wrong}");
        }
    }

    #[gpui::test]
    fn the_settings_choose_each_face(cx: &mut TestAppContext) {
        let settings = Settings {
            terminal_font_weight: 300.0,
            terminal_font_styles: FontStyles::BoldOnly,
            terminal_ligatures: false,
            terminal_fallback_fonts: "Mine, ".into(),
            ..Settings::default()
        };
        let fonts = Fonts::new(&settings, cx.text_system());
        assert_eq!(fonts.of(false, false).weight, FontWeight(300.0));
        assert_eq!(fonts.of(true, false).weight, FontWeight(700.0));
        assert_eq!(fonts.of(true, true).style, FontStyle::Normal);
        let fallbacks = fonts.of(false, false).fallbacks.as_ref().unwrap();
        assert_eq!(fallbacks.fallback_list()[..2], ["Mine", BUNDLED]);
        let calt = ("calt".to_owned(), 0);
        assert!(fonts.of(false, false).features.0.contains(&calt));
    }
}
