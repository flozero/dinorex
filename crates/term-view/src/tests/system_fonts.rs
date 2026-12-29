//! What the vendored text system makes of the fonts, with the real shaping.

use std::borrow::Cow;
use std::sync::Arc;

use gpui::{
    Font, FontFallbacks, FontFeatures, FontId, FontWeight, TextRun, TextSystem, WindowTextSystem,
    font, px,
};
use gpui_wgpu::CosmicTextSystem;

const INTER: &[u8] = include_bytes!("../../../ui/assets/fonts/inter/Inter-Regular.ttf");
const MONO: &[u8] =
    include_bytes!("../../../ui/assets/fonts/jetbrains-mono/JetBrainsMono-Regular.ttf");
const MONO_BOLD: &[u8] =
    include_bytes!("../../../ui/assets/fonts/jetbrains-mono/JetBrainsMono-Bold.ttf");
const MONO_ITALIC: &[u8] =
    include_bytes!("../../../ui/assets/fonts/jetbrains-mono/JetBrainsMono-Italic.ttf");

fn text_system(fonts: &[&[u8]]) -> WindowTextSystem {
    let system = CosmicTextSystem::new_without_system_fonts("Inter");
    let text = TextSystem::new(Arc::new(system));
    let fonts = fonts.iter().map(|font| Cow::Owned(font.to_vec()));
    text.add_fonts(fonts.collect()).unwrap();
    WindowTextSystem::new(Arc::new(text))
}

/// The font that draws the first character.
fn drawn_with(text: &WindowTextSystem, content: &'static str, font: Font) -> FontId {
    let run = TextRun {
        len: content.len(),
        font,
        ..Default::default()
    };
    text.shape_line(content.into(), px(16.), &[run], None).runs[0].font_id
}

/// Its weight, and whether it is italic.
fn look(text: &TextSystem, id: FontId) -> (u16, bool) {
    let table = text.font_table(id, *b"OS/2").unwrap();
    let table = ttf_parser::os2::Table::parse(&table).unwrap();
    let is_italic = table.style() == ttf_parser::Style::Italic;
    (table.weight().to_number(), is_italic)
}

/// The same font with an axis for the weight.
fn variable(font: &[u8]) -> Vec<u8> {
    let mut axis = Vec::new();
    for word in [1_u16, 0, 16, 2, 1, 20, 0, 4] {
        axis.extend(word.to_be_bytes());
    }
    axis.extend(b"wght");
    for weight in [100_u32, 400, 800] {
        axis.extend((weight << 16).to_be_bytes());
    }
    axis.extend([0; 4]);

    // One more line in the table of contents: what follows it moves by 16 bytes.
    let count = u16::from_be_bytes([font[4], font[5]]);
    let end = 12 + usize::from(count) * 16;
    let mut lines: Vec<Vec<u8>> = font[12..end].chunks(16).map(<[u8]>::to_vec).collect();
    for line in &mut lines {
        let place = u32::from_be_bytes([line[8], line[9], line[10], line[11]]) + 16;
        line[8..12].copy_from_slice(&place.to_be_bytes());
    }
    let mut line = b"fvar\0\0\0\0".to_vec();
    line.extend((font.len() as u32 + 16).to_be_bytes());
    line.extend((axis.len() as u32).to_be_bytes());
    lines.push(line);
    lines.sort();
    let head = [&font[..4], &(count + 1).to_be_bytes(), &font[6..12]].concat();
    [head, lines.concat(), font[end..].to_vec(), axis].concat()
}

#[test]
fn a_fallback_font_takes_the_style_that_the_font_makes_up() {
    let text = text_system(&[INTER, MONO, MONO_BOLD, MONO_ITALIC]);
    let asked = |features: &[(&str, u32)]| Font {
        features: FontFeatures(Arc::new(
            features
                .iter()
                .map(|(name, value)| ((*name).to_owned(), *value))
                .collect(),
        )),
        fallbacks: Some(FontFallbacks::from_fonts(vec!["JetBrains Mono".into()])),
        ..font("Inter")
    };
    let of = |features: &[(&str, u32)]| look(&text, drawn_with(&text, "┣", asked(features)));
    assert_eq!(of(&[]), (400, false));
    assert_eq!(
        of(&[("@wght", 700_f32.to_bits()), ("~bold", 1)]),
        (700, false)
    );
    assert_eq!(of(&[("~ital", 1)]), (400, true));
}

#[test]
fn a_variable_font_gives_the_weights_that_the_static_one_of_its_name_has_not() {
    let variable = variable(MONO);
    for fonts in [[MONO, &variable], [&variable, MONO]] {
        let text = text_system(&fonts);
        let bold = Font {
            weight: FontWeight::BOLD,
            ..font("JetBrains Mono")
        };
        let chosen = text.resolve_font(&bold);
        assert!(text.font_table(chosen, *b"fvar").is_some());
        // The shaping does not go to the other file.
        assert_eq!(drawn_with(&text, "a", bold), chosen);
        let regular = font("JetBrains Mono");
        let chosen = text.resolve_font(&regular);
        assert_eq!(drawn_with(&text, "a", regular), chosen);
        assert_eq!(text.all_font_names(), ["JetBrains Mono"]);
    }
}

#[test]
fn fonts_given_as_bytes_stay_when_the_system_is_read_again() {
    let text = text_system(&[MONO]);
    let mono = text.resolve_font(&font("JetBrains Mono"));
    text.rescan_fonts();
    assert!(!text.rescan_fonts());
    assert_eq!(look(&text, mono), (400, false));
    assert!(text.has_family(&"JetBrains Mono".into()));
}
