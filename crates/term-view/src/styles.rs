//! The faces of a font by their names, such as `Light` or `Medium Italic`.

use dinorex_ui::Settings;
use gpui::{Font, FontFeatures, FontStyle, FontWeight, TextSystem};

use crate::faces::Face;
use crate::fonts::family;

const WEIGHTS: [(&str, f32); 9] = [
    ("Thin", 100.0),
    ("ExtraLight", 200.0),
    ("Light", 300.0),
    ("Regular", 400.0),
    ("Medium", 500.0),
    ("SemiBold", 600.0),
    ("Bold", 700.0),
    ("ExtraBold", 800.0),
    ("Black", 900.0),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub weight: f32,
    pub is_italic: bool,
}

impl Style {
    /// `None` for an empty name, or one that says nothing.
    pub fn named(name: &str) -> Option<Self> {
        let name = name.to_lowercase().replace([' ', '-'], "");
        let is_italic = name.ends_with("italic");
        let weight = match name.trim_end_matches("italic") {
            "" if is_italic => 400.0,
            weight => {
                let mut all = WEIGHTS.iter();
                all.find(|(name, _)| name.to_lowercase() == weight)?.1
            }
        };
        Some(Self { weight, is_italic })
    }
}

/// The ones that the terminal font has, the upright ones first.
pub fn styles(settings: &Settings, text: &TextSystem) -> Vec<String> {
    let family = family(settings, text);
    let mut names = Vec::new();
    for (style, end) in [(FontStyle::Normal, ""), (FontStyle::Italic, " Italic")] {
        for (name, weight) in WEIGHTS {
            let font = Font {
                family: family.clone(),
                features: FontFeatures::default(),
                fallbacks: None,
                weight: FontWeight(weight),
                style,
            };
            let is_right = |face: Face| {
                face.has_weight(weight) && face.is_italic == (style == FontStyle::Italic)
            };
            if Face::of(&font, text).is_some_and(is_right) {
                names.push(format!("{name}{end}"));
            }
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_gives_a_weight_and_a_slant() {
        let read = |name| Style::named(name).map(|style| (style.weight, style.is_italic));
        assert_eq!(read("Light"), Some((300.0, false)));
        assert_eq!(read("Medium Italic"), Some((500.0, true)));
        assert_eq!(read("semi-bold"), Some((600.0, false)));
        assert_eq!(read("Italic"), Some((400.0, true)));
        assert_eq!(read(""), None);
        assert_eq!(read("Condensed"), None);
    }
}
