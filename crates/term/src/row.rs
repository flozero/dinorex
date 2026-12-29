//! The content of one row, ready to shape and paint.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

use ghostty_vt::render::{CellIteration, Colors};
use ghostty_vt::screen::{Cell as RawCell, CellContentTag, CellWide};
use ghostty_vt::style::{Id as StyleId, RgbColor, StyleColor, Underline};

use crate::Result;

/// Marks a cell that shows a part of an image. It is never drawn as text.
const IMAGE_PLACEHOLDER: char = '\u{10EEEE}';

#[derive(Debug, PartialEq)]
pub struct Row {
    /// The same key means the same content, in any row and any frame: keep shaped text by it.
    pub key: u64,
    /// The text of the cells one after the other. An empty cell is a space, and the empty cells
    /// at the end of the row are left out.
    pub text: String,
    pub cells: Vec<Cell>,
    /// Neighbor cells with the same style, from left to right, without holes.
    pub runs: Vec<Run>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Cell {
    /// Where its characters start in the text of the row.
    pub byte: u32,
    pub column: u16,
    /// Takes two columns.
    pub wide: bool,
}

impl Cell {
    pub fn width(&self) -> u16 {
        if self.wide { 2 } else { 1 }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Run {
    pub columns: Range<u16>,
    /// Its part of the text of the row.
    pub bytes: Range<usize>,
    pub style: Style,
}

/// Inverse and hidden text are already applied. Faint and blink are left to the drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Style {
    pub foreground: RgbColor,
    /// For bold text in one of the first eight colors: the bright one. The drawing decides.
    pub bright: Option<RgbColor>,
    /// `None`: the background of the terminal.
    pub background: Option<RgbColor>,
    pub bold: bool,
    pub italic: bool,
    pub faint: bool,
    pub blink: bool,
    pub strikethrough: bool,
    pub overline: bool,
    pub underline: Underline,
    /// `None`: the color of the text.
    pub underline_color: Option<RgbColor>,
}

impl Style {
    fn plain(foreground: RgbColor) -> Self {
        Style {
            foreground,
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

    /// Whether a space in this style can be seen.
    fn marks_spaces(&self) -> bool {
        self.background.is_some()
            || self.underline != Underline::None
            || self.strikethrough
            || self.overline
    }
}

/// Reads rows one after the other in the same memory.
#[derive(Default)]
pub(crate) struct RowReader {
    text: String,
    cells: Vec<Cell>,
    runs: Vec<Run>,
}

impl RowReader {
    pub fn read(&mut self, cells: &mut CellIteration, colors: &Colors) -> Result<()> {
        self.text.clear();
        self.cells.clear();
        self.runs.clear();
        let mut known = None;
        let mut column = 0;
        // How much is left once the empty end of the row is cut.
        let mut seen_cells = 0;
        let mut seen_bytes = 0;
        while let Some(cell) = cells.next() {
            let raw = cell.raw_cell()?;
            let width = match raw.wide()? {
                CellWide::Narrow => 1,
                CellWide::Wide => 2,
                CellWide::SpacerTail | CellWide::SpacerHead => {
                    column += 1;
                    continue;
                }
            };
            let (style, hidden) = read_style(cell, raw, colors, &mut known)?;
            let start = self.text.len();
            self.push_text(cell, raw, hidden)?;
            self.cells.push(Cell {
                byte: start as u32,
                column,
                wide: width == 2,
            });
            self.push_run(column..column + width, start..self.text.len(), style);
            if &self.text[start..] != " " || style.marks_spaces() {
                seen_cells = self.cells.len();
                seen_bytes = self.text.len();
            }
            // The other half of a wide cell comes next and counts for itself.
            column += 1;
        }
        self.cut(seen_cells, seen_bytes);
        Ok(())
    }

    fn push_text(&mut self, cell: &CellIteration, raw: RawCell, hidden: bool) -> Result<()> {
        if hidden || !raw.has_text()? {
            self.text.push(' ');
            return Ok(());
        }
        let character = char::from_u32(raw.codepoint()?).unwrap_or(' ');
        if character == IMAGE_PLACEHOLDER || character.is_control() {
            self.text.push(' ');
        } else if raw.content_tag()? == CellContentTag::CodepointGrapheme {
            cell.graphemes_utf8(&mut self.text)?;
        } else {
            self.text.push(character);
        }
        Ok(())
    }

    fn push_run(&mut self, columns: Range<u16>, bytes: Range<usize>, style: Style) {
        match self.runs.last_mut() {
            Some(run) if run.style == style => {
                run.columns.end = columns.end;
                run.bytes.end = bytes.end;
            }
            _ => self.runs.push(Run {
                columns,
                bytes,
                style,
            }),
        }
    }

    fn cut(&mut self, cells: usize, bytes: usize) {
        self.cells.truncate(cells);
        self.text.truncate(bytes);
        self.runs.retain(|run| run.bytes.start < bytes);
        if let (Some(cell), Some(run)) = (self.cells.last(), self.runs.last_mut()) {
            run.bytes.end = bytes;
            run.columns.end = cell.column + cell.width();
        }
    }

    pub fn key(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.text.hash(&mut hasher);
        self.runs.hash(&mut hasher);
        // The columns say which characters share a cell.
        self.cells.hash(&mut hasher);
        hasher.finish()
    }

    pub fn row(&self, key: u64) -> Row {
        Row {
            key,
            text: self.text.clone(),
            cells: self.cells.clone(),
            runs: self.runs.clone(),
        }
    }
}

/// The style of the cell before, which is often the same.
type KnownStyle = Option<(StyleId, (Style, bool))>;

/// The style of a cell, and whether its text is hidden.
fn read_style(
    cell: &CellIteration,
    raw: RawCell,
    colors: &Colors,
    known: &mut KnownStyle,
) -> Result<(Style, bool)> {
    let only_background = matches!(
        raw.content_tag()?,
        CellContentTag::BgColorPalette | CellContentTag::BgColorRgb
    );
    if only_background {
        let style = Style {
            background: cell.bg_color()?,
            ..Style::plain(colors.foreground)
        };
        return Ok((style, false));
    }
    let id = raw.style_id()?;
    if let Some((known_id, style)) = known
        && *known_id == id
    {
        return Ok(*style);
    }
    let style = resolve_style(cell, colors)?;
    *known = Some((id, style));
    Ok(style)
}

fn resolve_style(cell: &CellIteration, colors: &Colors) -> Result<(Style, bool)> {
    let style = cell.style()?;
    let mut foreground = cell.fg_color()?.unwrap_or(colors.foreground);
    let mut background = cell.bg_color()?;
    if style.inverse {
        let below = background.unwrap_or(colors.background);
        background = Some(foreground);
        foreground = below;
    }
    let bright = match style.fg_color {
        StyleColor::Palette(index) if style.bold && !style.inverse && index.0 < 8 => {
            Some(colors.palette[usize::from(index.0) + 8])
        }
        _ => None,
    };
    let underline_color = match style.underline_color {
        StyleColor::None => None,
        StyleColor::Palette(index) => Some(colors.palette[usize::from(index.0)]),
        StyleColor::Rgb(color) => Some(color),
    };
    let resolved = Style {
        foreground,
        bright,
        background,
        bold: style.bold,
        italic: style.italic,
        faint: style.faint,
        blink: style.blink,
        strikethrough: style.strikethrough,
        overline: style.overline,
        underline: style.underline,
        underline_color,
    };
    Ok((resolved, style.invisible))
}
