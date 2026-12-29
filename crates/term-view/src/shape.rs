//! From the text of a row to the glyphs of the font, in their cells.

use std::collections::HashMap;
use std::rc::Rc;

use dinorex_term::{Cell, Row, Style};
use gpui::{
    Font, FontFallbacks, FontId, GlyphId, Pixels, ShapedLine, SharedString, TextRun,
    WindowTextSystem, px,
};

use crate::cell::CellMetrics;
use crate::sprite::Shape;

/// The icons of Nerd Fonts, in the binary.
const ICON_FONT: &str = "Symbols Nerd Font";
pub const ICONS: &[u8] = include_bytes!("../assets/symbols-nerd-font/SymbolsNerdFont-Regular.ttf");
/// Where the characters come from that the font of the user does not have.
const FALLBACKS: [&str; 3] = ["JetBrains Mono", ICON_FONT, "Noto Color Emoji"];
/// More words than a few full screens. Above it, start again.
const MOST_WORDS: usize = 20_000;

/// One glyph, placed from the left of its word and from the baseline.
#[derive(Clone, Copy, Debug)]
pub struct Glyph {
    /// The column of its character, from the first of the word.
    pub column: u16,
    /// In device pixels, without the ones of the column.
    pub x: f32,
    pub y: f32,
    pub font: FontId,
    pub id: GlyphId,
    pub size: Pixels,
    pub emoji: bool,
}

/// Neighbor cells that are shaped together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Word {
    /// Its cells in the row.
    pub first: usize,
    pub end: usize,
    /// Its characters are all in the terminal font.
    plain: bool,
}

#[derive(PartialEq, Eq, Hash)]
struct WordKey {
    text: Box<str>,
    bold: bool,
    italic: bool,
    /// How many columns the word can take. 0 for the text of the terminal font.
    room: u16,
}

pub struct Shaper {
    family: SharedString,
    font_size: Pixels,
    pub metrics: CellMetrics,
    main: FontId,
    icons: Option<ttf_parser::Face<'static>>,
    in_font: HashMap<char, bool>,
    words: HashMap<WordKey, Rc<[Glyph]>>,
    shapes: HashMap<Box<str>, Option<Shape>>,
}

impl Shaper {
    pub fn new(
        family: SharedString,
        font_size: Pixels,
        scale: f32,
        text: &WindowTextSystem,
    ) -> Self {
        let main = text.resolve_font(&font(&family, false, false));
        Shaper {
            metrics: CellMetrics::new(text, main, font_size, scale),
            family,
            font_size,
            main,
            icons: ttf_parser::Face::parse(ICONS, 0).ok(),
            in_font: HashMap::new(),
            words: HashMap::new(),
            shapes: HashMap::new(),
        }
    }

    pub fn fits(&self, family: &SharedString, font_size: Pixels, scale: f32) -> bool {
        self.family == *family && self.font_size == font_size && self.metrics.scale == scale
    }

    /// The shape of a character that we draw ourselves. `None` if it comes from a font.
    pub fn shape_of(&mut self, content: &str) -> Option<Shape> {
        // They all take three bytes or more, and most text does not.
        if content.len() < 3 {
            return None;
        }
        if let Some(shape) = self.shapes.get(content) {
            return shape.clone();
        }
        let shape = Shape::of_text(content, self.metrics.sprite());
        self.shapes.insert(content.into(), shape.clone());
        shape
    }

    /// Splits cells with the same style where there are spaces and characters of other fonts.
    pub fn words(
        &mut self,
        row: &Row,
        cells: std::ops::Range<usize>,
        text: &WindowTextSystem,
    ) -> Vec<Word> {
        let mut words: Vec<Word> = Vec::new();
        for index in cells {
            let content = cell_text(row, index);
            if content == " " {
                continue;
            }
            let plain = self.is_plain(content, text);
            match words.last_mut() {
                Some(word) if plain && word.plain && word.end == index => word.end = index + 1,
                _ => words.push(Word {
                    first: index,
                    end: index + 1,
                    plain,
                }),
            }
        }
        words
    }

    fn is_plain(&mut self, content: &str, text: &WindowTextSystem) -> bool {
        if content.is_ascii() {
            return true;
        }
        content.chars().all(|character| {
            *self
                .in_font
                .entry(character)
                .or_insert_with(|| text.advance(self.main, px(16.0), character).is_ok())
        })
    }

    pub fn shape(
        &mut self,
        row: &Row,
        word: Word,
        style: &Style,
        text: &WindowTextSystem,
    ) -> Rc<[Glyph]> {
        let cells = &row.cells[word.first..word.end];
        let start = cells[0].byte as usize;
        let content = &row.text[start..cell_end(row, word.end - 1)];
        let key = WordKey {
            text: content.into(),
            bold: style.bold,
            italic: style.italic,
            room: if word.plain {
                0
            } else {
                self.room(row, word.first)
            },
        };
        if let Some(glyphs) = self.words.get(&key) {
            return glyphs.clone();
        }
        let line = self.line(content, style, text);
        let glyphs: Rc<[Glyph]> = if word.plain {
            self.place(&line, cells).into()
        } else {
            self.fit(&line, key.room, content).into()
        };
        if self.words.len() >= MOST_WORDS {
            self.words.clear();
        }
        self.words.insert(key, glyphs.clone());
        glyphs
    }

    /// Shapes text at the size of the terminal, in device pixels.
    fn line(&self, content: &str, style: &Style, text: &WindowTextSystem) -> ShapedLine {
        let run = TextRun {
            len: content.len(),
            font: font(&self.family, style.bold, style.italic),
            ..Default::default()
        };
        let size = px(self.font_size.as_f32() * self.metrics.scale);
        text.shape_line(SharedString::from(content.to_string()), size, &[run], None)
    }

    /// Glyphs of the terminal font: each one goes in the cell of its character. The parts of a
    /// ligature keep their distance from it.
    fn place(&self, line: &ShapedLine, cells: &[Cell]) -> Vec<Glyph> {
        let first = cells[0];
        let mut glyphs = Vec::new();
        for run in &line.runs {
            for glyph in &run.glyphs {
                let byte = first.byte + glyph.index as u32;
                let index = cells.partition_point(|cell| cell.byte <= byte) - 1;
                let natural = index as f32 * self.metrics.advance;
                glyphs.push(Glyph {
                    column: cells[index].column - first.column,
                    x: glyph.position.x.as_f32() - natural + self.metrics.inset,
                    y: glyph.position.y.as_f32(),
                    font: run.font_id,
                    id: glyph.id,
                    size: self.font_size,
                    emoji: glyph.is_emoji,
                });
            }
        }
        glyphs
    }

    /// Glyphs of another font: made smaller if they are too large for their cells, and centered.
    fn fit(&self, line: &ShapedLine, room: u16, content: &str) -> Vec<Glyph> {
        let metrics = &self.metrics;
        let width = line.width().as_f32();
        let cells = f32::from(room) * metrics.width;
        let icon = content.chars().next().filter(|first| is_icon(*first));
        let mut ratio = 1.0;
        let mut up = 0.0;
        let mut left = (cells - width) / 2.0;
        if let Some(ink) = icon.and_then(|icon| self.ink(icon)) {
            let (ink_width, ink_height) = (ink.right - ink.left, ink.top - ink.bottom);
            // One cell for the icon, up to one and a half when a space follows.
            let most = metrics.width * if room > 1 { 1.5 } else { 1.0 };
            ratio = (most / ink_width)
                .min(metrics.height * 0.8 / ink_height)
                .min(1.0);
            let taken = (ink_width * ratio).max(metrics.width);
            left = (taken - ink_width * ratio) / 2.0 - ink.left * ratio;
            let middle = (ink.top + ink.bottom) / 2.0;
            up = metrics.baseline - metrics.height / 2.0 - middle * ratio;
        } else if width > cells {
            ratio = cells / width;
            left = 0.0;
        }
        let mut glyphs = Vec::new();
        for run in &line.runs {
            for glyph in &run.glyphs {
                glyphs.push(Glyph {
                    column: 0,
                    x: glyph.position.x.as_f32() * ratio + left,
                    y: glyph.position.y.as_f32() * ratio - up,
                    font: run.font_id,
                    id: glyph.id,
                    size: self.font_size * ratio,
                    emoji: glyph.is_emoji,
                });
            }
        }
        glyphs
    }

    /// Where an icon is drawn, in device pixels from its start on the baseline. Up is positive.
    fn ink(&self, icon: char) -> Option<Ink> {
        let icons = self.icons.as_ref()?;
        let bounds = icons.glyph_bounding_box(icons.glyph_index(icon)?)?;
        let size = self.font_size.as_f32() * self.metrics.scale;
        let unit = size / f32::from(icons.units_per_em());
        Some(Ink {
            left: f32::from(bounds.x_min) * unit,
            right: f32::from(bounds.x_max) * unit,
            top: f32::from(bounds.y_max) * unit,
            bottom: f32::from(bounds.y_min) * unit,
        })
    }

    /// The columns a character of another font can take. An icon can use the space after it.
    fn room(&self, row: &Row, index: usize) -> u16 {
        let cell = row.cells[index];
        let icon = cell_text(row, index).chars().next().is_some_and(is_icon);
        let free = index + 1 >= row.cells.len() || cell_text(row, index + 1) == " ";
        if icon && free { 2 } else { cell.width() }
    }
}

struct Ink {
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
}

pub fn cell_text(row: &Row, index: usize) -> &str {
    &row.text[row.cells[index].byte as usize..cell_end(row, index)]
}

fn cell_end(row: &Row, index: usize) -> usize {
    match row.cells.get(index + 1) {
        Some(next) => next.byte as usize,
        None => row.text.len(),
    }
}

fn font(family: &SharedString, bold: bool, italic: bool) -> Font {
    let fallbacks = FALLBACKS.map(str::to_string).to_vec();
    let mut font = gpui::font(family.clone());
    font.fallbacks = Some(FontFallbacks::from_fonts(fallbacks));
    if bold {
        font = font.bold();
    }
    if italic {
        font = font.italic();
    }
    font
}

/// The private characters that icon fonts use.
fn is_icon(character: char) -> bool {
    matches!(character, '\u{E000}'..='\u{F8FF}' | '\u{F0000}'..='\u{FFFFD}')
}
