//! What to paint for one row, worked out once for each content.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

use dinorex_term::{Frame, Rgb, Row, Run, Style, Underline};
use gpui::{Hsla, WindowTextSystem, rgb};

use crate::ink::Ink;
use crate::shape::{Glyph, Shaper, cell_text};
use crate::sprite::Shape;

#[derive(Default)]
pub struct RowDrawing {
    pub backgrounds: Vec<(Range<u16>, Hsla)>,
    pub glyphs: Vec<PlacedGlyph>,
    pub sprites: Vec<PlacedSprite>,
    pub lines: Vec<TextLine>,
}

pub struct PlacedGlyph {
    /// The columns of its word, for the cursor on a ligature.
    pub word: Range<u16>,
    /// Its place is from this column.
    pub column: u16,
    pub glyph: Glyph,
    pub color: Hsla,
    pub blink: bool,
}

/// A character that we draw ourselves.
pub struct PlacedSprite {
    pub column: u16,
    pub shape: Shape,
    pub color: Hsla,
    pub blink: bool,
}

/// A line under, over or through text.
pub struct TextLine {
    pub columns: Range<u16>,
    pub kind: TextLineKind,
    pub color: Hsla,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextLineKind {
    Under(Underline),
    Over,
    Through,
}

/// The look of a pane without the focus: colors go toward the ones behind it. With transparent
/// colors, everything that overlaps would show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dim {
    /// An opaque color.
    pub behind: Hsla,
    /// What is left of the content, from 0 to 1.
    pub opacity: f32,
}

impl Dim {
    pub fn apply(&self, color: Hsla) -> Hsla {
        let mixed = self.behind.blend(color.alpha(self.opacity));
        mixed.alpha(color.a)
    }
}

/// The drawings of the rows on screen, by [`Row::key`].
#[derive(Default)]
pub struct RowCache {
    dim: Option<Dim>,
    ink: Ink,
    /// The one of the terminal.
    background: Rgb,
    rows: HashMap<u64, Rc<RowDrawing>>,
}

impl RowCache {
    pub fn get(
        &mut self,
        row: &Row,
        shaper: &mut Shaper,
        text: &WindowTextSystem,
    ) -> Rc<RowDrawing> {
        self.rows
            .entry(row.key)
            .or_insert_with(|| {
                let ink = |style: &Style| self.ink.of(style, self.background);
                Rc::new(draw(row, self.dim, ink, shaper, text))
            })
            .clone()
    }

    pub fn set_dim(&mut self, dim: Option<Dim>) {
        if self.dim != dim {
            self.dim = dim;
            self.clear();
        }
    }

    pub fn set_ink(&mut self, ink: Ink) {
        if self.ink != ink {
            self.ink = ink;
            self.clear();
        }
    }

    pub fn set_background(&mut self, background: Rgb) {
        if self.background != background {
            self.background = background;
            self.clear();
        }
    }

    /// Forgets the rows that left the screen.
    pub fn keep(&mut self, frame: &Frame) {
        if self.rows.len() <= frame.lines.len() * 4 {
            return;
        }
        let used: HashSet<u64> = frame.lines.iter().map(|line| line.row.key).collect();
        self.rows.retain(|key, _| used.contains(key));
    }

    pub fn clear(&mut self) {
        self.rows.clear();
    }
}

pub fn color(color: Rgb) -> Hsla {
    let value = u32::from(color.r) << 16 | u32::from(color.g) << 8 | u32::from(color.b);
    rgb(value).into()
}

fn draw(
    row: &Row,
    dim: Option<Dim>,
    ink: impl Fn(&Style) -> Rgb,
    shaper: &mut Shaper,
    text: &WindowTextSystem,
) -> RowDrawing {
    let color = |value: Rgb| match dim {
        Some(dim) => dim.apply(color(value)),
        None => color(value),
    };
    let mut drawing = RowDrawing::default();
    for run in &row.runs {
        if let Some(background) = run.style.background {
            drawing
                .backgrounds
                .push((run.columns.clone(), color(background)));
        }
        let faded = |value: Rgb| match run.style.faint {
            true => color(value).opacity(0.5),
            false => color(value),
        };
        let own = run.style.foreground;
        let asked = ink(&run.style);
        let ink = faded(asked);
        let own = if asked == own { ink } else { faded(own) };
        let first = row
            .cells
            .partition_point(|cell| cell.column < run.columns.start);
        let end = row
            .cells
            .partition_point(|cell| cell.column < run.columns.end);
        // Sprites cut the text in parts.
        let mut start = first;
        for index in first..end {
            if let Some(shape) = shaper.shape_of(cell_text(row, index)) {
                add_text(&mut drawing, row, start..index, run, ink, shaper, text);
                drawing.sprites.push(PlacedSprite {
                    column: row.cells[index].column,
                    shape,
                    color: own,
                    blink: run.style.blink,
                });
                start = index + 1;
            }
        }
        add_text(&mut drawing, row, start..end, run, ink, shaper, text);
        let line_color = run.style.underline_color.map_or(ink, color);
        add_lines(&mut drawing, run, ink, line_color);
    }
    drawing
}

fn add_text(
    drawing: &mut RowDrawing,
    row: &Row,
    cells: Range<usize>,
    run: &Run,
    ink: Hsla,
    shaper: &mut Shaper,
    text: &WindowTextSystem,
) {
    for word in shaper.words(row, cells, text) {
        let first = row.cells[word.first].column;
        let last = row.cells[word.end - 1];
        for glyph in shaper.shape(row, word, &run.style, text).iter() {
            drawing.glyphs.push(PlacedGlyph {
                word: first..last.column + last.width(),
                column: first + glyph.column,
                glyph: *glyph,
                color: ink,
                blink: run.style.blink,
            });
        }
    }
}

fn add_lines(drawing: &mut RowDrawing, run: &Run, ink: Hsla, under: Hsla) {
    let style = &run.style;
    let mut add = |kind, color| {
        drawing.lines.push(TextLine {
            columns: run.columns.clone(),
            kind,
            color,
        });
    };
    if style.underline != Underline::None {
        add(TextLineKind::Under(style.underline), under);
    }
    if style.overline {
        add(TextLineKind::Over, ink);
    }
    if style.strikethrough {
        add(TextLineKind::Through, ink);
    }
}
