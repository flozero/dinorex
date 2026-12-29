//! What a font family really has. Asked for a bold or an italic that it has not, the text system
//! gives the nearest face, which is upright or thin.

use gpui::{Font, TextSystem};
use ttf_parser::{Tag, fvar, os2};

/// The least weight that reads as bold.
const BOLD: f32 = 600.0;

/// What the face that the text system gives for a font is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    pub is_bold: bool,
    /// From the lightest to the boldest. The same twice for a font that is not variable.
    weights: (f32, f32),
    pub is_italic: bool,
    /// The axis of a variable font that slants it, and its value.
    pub slant: Option<(&'static str, f32)>,
}

impl Face {
    /// `None` when the system says nothing of the font: it is then taken as right.
    pub fn of(font: &Font, text: &TextSystem) -> Option<Self> {
        let id = text.resolve_font(font);
        let style = text.font_table(id, *b"OS/2")?;
        let style = os2::Table::parse(&style)?;
        let axes = text.font_table(id, *b"fvar");
        let axes = axes.as_deref().and_then(fvar::Table::parse);
        let axis = |tag: &[u8; 4]| {
            let axes = axes?;
            let mut all = axes.axes.into_iter();
            all.find(|axis| axis.tag == Tag::from_bytes(tag))
        };
        let own = f32::from(style.weight().to_number());
        let weights = axis(b"wght").map_or((own, own), |axis| (axis.min_value, axis.max_value));
        // A negative angle leans to the right, as italics do.
        let slant = axis(b"slnt").filter(|axis| axis.min_value < 0.0);
        let slant = slant.map(|axis| ("@slnt", axis.min_value));
        let italic = axis(b"ital").filter(|axis| axis.max_value > 0.0);
        let italic = italic.map(|axis| ("@ital", axis.max_value));
        Some(Self {
            is_bold: own.max(weights.1) >= BOLD,
            weights,
            is_italic: style.style() != ttf_parser::Style::Normal,
            slant: italic.or(slant),
        })
    }

    pub fn has_weight(&self, weight: f32) -> bool {
        (self.weights.0..=self.weights.1).contains(&weight)
    }
}
