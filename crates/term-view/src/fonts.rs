//! The fonts of terminal text, from the settings.
//!
//! A family that is not installed never leaves text without a shape: the terminal font becomes
//! the one of dinorex, and the bold and italic ones become the terminal font.

use dinorex_ui::{ICON_FONT, Settings};
use gpui::{Font, FontFallbacks, FontFeatures, FontStyle, FontWeight, SharedString, TextSystem};
use std::sync::Arc;

use crate::cell::Spacing;
use crate::faces::Face;
use crate::styles::Style;

/// Not axes nor features: the renderer thickens or slants the glyphs of a face that has no such
/// style.
const MADE_BOLD: &str = "~bold";
const MADE_ITALIC: &str = "~ital";

/// How much heavier than the rest bold text is.
const BOLDER: f32 = 300.0;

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
        let chosen = Style::named(&settings.terminal_font_style);
        let regular = chosen.unwrap_or(Style {
            weight: settings.terminal_font_weight,
            is_italic: false,
        });
        let face = |family: &SharedString, bold: bool, italic: bool| {
            let bold = bold && styles.bold();
            let italic = italic && styles.italic() || regular.is_italic;
            let weight = regular.weight;
            let weight = if bold {
                (weight + BOLDER).min(900.0)
            } else {
                weight
            };
            let mut font = Font {
                family: family.clone(),
                features: FontFeatures::default(),
                fallbacks: Some(fallbacks.clone()),
                weight: FontWeight(weight),
                style: match italic {
                    true => FontStyle::Italic,
                    false => FontStyle::Normal,
                },
            };
            let made = made_up(&font, bold, italic, settings, text);
            font.features = features(settings, weight, made);
            font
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

/// What gives a style to a face that does not have it.
fn made_up(
    font: &Font,
    bold: bool,
    italic: bool,
    settings: &Settings,
    text: &TextSystem,
) -> Vec<(&'static str, f32)> {
    let Some(face) = Face::of(font, text).filter(|_| bold || italic) else {
        return Vec::new();
    };
    let make = settings.terminal_made_up_styles;
    let slant = (italic && !face.is_italic).then(|| match face.slant {
        Some(axis) => Some(axis),
        None => make.then_some((MADE_ITALIC, 1.0)),
    });
    let thick = (bold && !face.is_bold && make).then_some((MADE_BOLD, 1.0));
    slant.flatten().into_iter().chain(thick).collect()
}

/// The styles that the terminal font does not have: bold, then italic.
pub fn missing_styles(settings: &Settings, text: &TextSystem) -> (bool, bool) {
    let has = |style: FontStyle, weight: f32, has: fn(Face) -> bool| {
        let font = Font {
            family: family(settings, text),
            features: FontFeatures::default(),
            fallbacks: None,
            weight: FontWeight(weight),
            style,
        };
        Face::of(&font, text).is_none_or(has)
    };
    let weight = settings.terminal_font_weight;
    let bold = has(FontStyle::Normal, 700.0, |face| face.is_bold);
    let italic = |face: Face| face.is_italic || face.slant.is_some();
    (!bold, !has(FontStyle::Italic, weight, italic))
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
fn features(settings: &Settings, weight: f32, made: Vec<(&'static str, f32)>) -> FontFeatures {
    let mut all = vec![("@wght".to_owned(), weight.to_bits())];
    all.extend(
        made.into_iter()
            .map(|(name, value)| (name.to_owned(), value.to_bits())),
    );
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
        // The bold of a light font is not an extra heavy one.
        assert_eq!(fonts.of(true, false).weight, FontWeight(600.0));
        assert_eq!(fonts.of(true, true).style, FontStyle::Normal);
        let fallbacks = fonts.of(false, false).fallbacks.as_ref().unwrap();
        assert_eq!(fallbacks.fallback_list()[..2], ["Mine", BUNDLED]);
        let calt = ("calt".to_owned(), 0);
        assert!(fonts.of(false, false).features.0.contains(&calt));
    }
}
