//! The size of a cell and where text sits in it, the way Ghostty measures them.

use gpui::{FontId, Pixels, TextSystem, px};
use ttf_parser::{hhea, os2, post};

use crate::sprite::SpriteCell;

/// Added to a cell, as a part of its size. 0 is the size of the font.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spacing {
    pub letters: f32,
    pub lines: f32,
}

/// All in device pixels. What must be sharp is a whole number of them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CellMetrics {
    pub scale: f32,
    pub width: f32,
    pub height: f32,
    /// How far the font goes to the right for one character, before rounding.
    pub advance: f32,
    /// From the left of the cell to where its text starts.
    pub inset: f32,
    /// These are from the top of the cell.
    pub baseline: f32,
    pub underline: f32,
    pub strike: f32,
    pub line: f32,
}

impl CellMetrics {
    /// `spacing` is what the user adds between the characters and between the lines, as a part of
    /// the cell.
    pub fn new(
        text: &TextSystem,
        font: FontId,
        font_size: Pixels,
        scale: f32,
        spacing: Spacing,
    ) -> Self {
        let size = font_size.as_f32() * scale;
        let face = Face::read(text, font, size);
        let advance = (' '..='~')
            .filter_map(|character| text.advance(font, px(size), character).ok())
            .map(|advance| advance.width.as_f32())
            .fold(0.0, f32::max);
        let advance = if advance > 0.0 { advance } else { size * 0.6 };
        Self::place(face, advance, scale).spaced(spacing)
    }

    /// The text stays in the middle of the cell.
    fn spaced(self, spacing: Spacing) -> Self {
        let width = (self.width * (1.0 + spacing.letters)).round().max(1.0);
        let height = (self.height * (1.0 + spacing.lines)).round().max(1.0);
        let down = ((height - self.height) / 2.0).round();
        let baseline = self.baseline + down;
        CellMetrics {
            width,
            height,
            inset: self.inset + ((width - self.width) / 2.0).round(),
            baseline,
            underline: (self.underline + down).min(height - self.line),
            strike: self.strike + down,
            ..self
        }
    }

    /// Rounds the cell and puts the text in its middle.
    fn place(face: Face, advance: f32, scale: f32) -> Self {
        let width = advance.round().max(1.0);
        let face_height = face.ascent - face.descent + face.gap;
        let height = face_height.round().max(1.0);
        let below = face.gap / 2.0 - face.descent - (height - face_height) / 2.0;
        let baseline = height - below.round();
        let line = face.line.ceil().max(1.0);
        // An underline stays in the cell even if the font puts it lower.
        let underline = (baseline - face.underline).round().min(height - line);
        CellMetrics {
            scale,
            width,
            height,
            advance,
            inset: ((width - advance) / 2.0).max(0.0).round(),
            baseline,
            underline,
            strike: (baseline - face.strike).round(),
            line,
        }
    }

    pub fn sprite(&self) -> SpriteCell {
        SpriteCell {
            width: self.width as u32,
            height: self.height as u32,
            line: self.line as u32,
        }
    }

    /// From device pixels to the ones of the window.
    pub fn px(&self, device: f32) -> Pixels {
        px(device / self.scale)
    }
}

/// What the font says, in device pixels. Up is positive.
struct Face {
    ascent: f32,
    descent: f32,
    gap: f32,
    underline: f32,
    strike: f32,
    line: f32,
}

impl Face {
    fn read(text: &TextSystem, font: FontId, size: f32) -> Self {
        let metrics = text.font_metrics(font);
        let unit = size / metrics.units_per_em.max(1) as f32;
        let hhea = text.font_table(font, *b"hhea");
        let hhea = hhea.as_deref().and_then(hhea::Table::parse);
        let os2 = text.font_table(font, *b"OS/2");
        let os2 = os2.as_deref().and_then(os2::Table::parse);
        let post = text.font_table(font, *b"post");
        let post = post.as_deref().and_then(post::Table::parse);

        let from_hhea = hhea
            .filter(|table| table.ascender != 0 || table.descender != 0)
            .map(|table| (table.ascender, table.descender, table.line_gap));
        let typographic = os2.map(|table| {
            let ascent = table.typographic_ascender();
            let descent = table.typographic_descender();
            (ascent, descent, table.typographic_line_gap())
        });
        let prefers_typographic = os2.is_some_and(|table| table.use_typographic_metrics());
        let vertical = if prefers_typographic {
            typographic
        } else {
            from_hhea.or(typographic)
        };
        let (ascent, descent, gap) = match vertical {
            Some((ascent, descent, gap)) => (f32::from(ascent), f32::from(descent), f32::from(gap)),
            None => (metrics.ascent, metrics.descent, metrics.line_gap),
        };

        let underline = post
            .map(|table| table.underline_metrics)
            .filter(|line| line.thickness > 0);
        let strike = os2
            .map(|table| table.strikeout_metrics())
            .filter(|line| line.thickness > 0);
        let line = underline.map_or(metrics.units_per_em as f32 * 0.05, |line| {
            f32::from(line.thickness)
        });
        Face {
            ascent: ascent * unit,
            descent: descent * unit,
            gap: gap * unit,
            underline: underline.map_or(-line, |line| f32::from(line.position)) * unit,
            strike: strike.map_or(metrics.x_height / 2.0, |line| f32::from(line.position)) * unit,
            line: line * unit,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// JetBrains Mono: 1020 up, 300 down and 600 across, for 1000 units.
    fn metrics(size: f32, scale: f32) -> CellMetrics {
        let unit = size * scale / 1000.0;
        let face = Face {
            ascent: 1020.0 * unit,
            descent: -300.0 * unit,
            gap: 0.0,
            underline: -155.0 * unit,
            strike: 320.0 * unit,
            line: 50.0 * unit,
        };
        CellMetrics::place(face, 600.0 * unit, scale)
    }

    #[test]
    fn a_cell_is_whole_pixels_at_every_scale() {
        for (scale, width, height) in [(1.0, 8.0, 17.0), (1.25, 10.0, 21.0), (2.0, 16.0, 34.0)] {
            let cell = metrics(13.0, scale);
            assert_eq!((cell.width, cell.height), (width, height), "at {scale}");
        }
    }

    #[test]
    fn spacing_keeps_the_text_in_the_middle() {
        let cell = metrics(13.0, 1.0);
        assert_eq!(cell.spaced(Spacing::default()), cell);
        let (letters, lines) = (0.25, 0.5);
        let wide = cell.spaced(Spacing { letters, lines });
        assert_eq!((wide.width, wide.height), (10.0, 26.0));
        assert_eq!(
            (wide.inset, wide.baseline),
            (cell.inset + 1.0, cell.baseline + 5.0)
        );
        let lines = -0.2;
        let tight = cell.spaced(Spacing { letters, lines });
        assert!(tight.underline + tight.line <= tight.height);
    }

    #[test]
    fn lines_stay_in_the_cell() {
        for size in 6..40 {
            for scale in [1.0, 1.25, 1.5, 2.0] {
                let cell = metrics(size as f32, scale);
                assert!(cell.underline > cell.baseline);
                assert!(cell.underline + cell.line <= cell.height);
                assert!(cell.strike < cell.baseline);
            }
        }
    }
}
