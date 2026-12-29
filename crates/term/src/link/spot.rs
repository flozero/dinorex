//! Reads the text around a cell.

use std::ops::Range;

use ghostty_vt::screen::{CellWide, GridRef};
use ghostty_vt::terminal::{Point, PointCoordinate, PointSpace};
use ghostty_vt::{Error, Terminal};

use super::{Files, Link, Span, Target, file, web};
use crate::Result;
use crate::selection::{Position, cell_at};

/// How many wrapped rows are read above and below. A longer line is not a link.
const MAX_ROWS: u32 = 64;

/// The text around the pointer. It can leave the terminal: looking for files can take time, so
/// call [`Spot::link`] away from the thread that draws.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    /// The whole line, with its wrapped rows.
    text: Vec<char>,
    /// The cell of each character.
    cells: Vec<Cell>,
    /// The character under the pointer.
    at: usize,
    /// The link that the program put on this cell.
    marked: Option<Marked>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Cell {
    row: i32,
    column: u16,
    width: u16,
}

#[derive(Clone, Debug, PartialEq)]
struct Marked {
    address: String,
    text: String,
    spans: Vec<Span>,
}

impl Spot {
    /// The link here, if any. Give `None` when the program shows the files of a machine that
    /// cannot be asked, or of a container: then only addresses are links.
    pub fn link(&self, files: Option<&Files>) -> Option<Link> {
        if let Some(marked) = &self.marked {
            return Some(Link {
                target: Target::of_address(&marked.address, files)?,
                text: marked.text.clone(),
                spans: marked.spans.clone(),
            });
        }
        if let Some(range) = web::find(&self.text, self.at) {
            let address: String = self.text[range.clone()].iter().collect();
            return Some(self.build(range, Target::of_address(&address, files)?));
        }
        let found = file::find(&self.text, self.at, files?)?;
        Some(self.build(found.range, found.target))
    }

    /// The links in the whole line, from left to right.
    pub fn links(&self, files: Option<&Files>) -> Vec<Link> {
        if self.marked.is_some() {
            return self.link(files).into_iter().collect();
        }
        let mut spot = self.clone();
        let mut links = Vec::new();
        spot.at = 0;
        while spot.at < spot.text.len() {
            // The start of each word is enough: a link has no space before its first character.
            let starts = spot.at == 0 || !is_part_of_word(spot.text[spot.at - 1]);
            if !starts || !is_part_of_word(spot.text[spot.at]) {
                spot.at += 1;
                continue;
            }
            match spot.link(files) {
                Some(link) => {
                    let last = link.spans.last().map(|span| (span.row, span.columns.end));
                    spot.at += 1;
                    while spot.at < spot.cells.len()
                        && last > Some((spot.cells[spot.at].row, spot.cells[spot.at].column))
                    {
                        spot.at += 1;
                    }
                    links.push(link);
                }
                None => spot.at += 1,
            }
        }
        links
    }

    /// The cells of the address here, of any kind.
    pub(crate) fn address_spans(&self) -> Option<Vec<Span>> {
        Some(self.spans(web::find(&self.text, self.at)?))
    }

    /// One spot for each line on screen, and one for each link that a program put there.
    pub(crate) fn read_all(terminal: &Terminal) -> Result<Vec<Self>> {
        let mut spots: Vec<Spot> = Vec::new();
        let grid = Grid::new(terminal)?;
        let mut knows_line = false;
        for row in 0..grid.rows {
            knows_line &= grid.at(row, 0)?.row()?.is_wrap_continuation()?;
            let mut last_address = None;
            for column in 0..grid.columns {
                let address = address_of(&grid.at(row, column)?)?;
                let is_new = match address {
                    Some(_) => address != last_address,
                    None => !std::mem::replace(&mut knows_line, true),
                };
                last_address = address;
                if !is_new {
                    continue;
                }
                let at = Position {
                    x: f64::from(column) + 0.5,
                    y: f64::from(row) + 0.5,
                };
                let Some(spot) = Self::read(terminal, at, 0.0)? else {
                    continue;
                };
                // A link over several rows was met on its first one.
                let is_known =
                    spot.marked.is_some() && spots.iter().any(|other| other.marked == spot.marked);
                if !is_known {
                    spots.push(spot);
                }
            }
        }
        Ok(spots)
    }

    fn build(&self, range: Range<usize>, target: Target) -> Link {
        Link {
            target,
            spans: self.spans(range.clone()),
            text: self.text[range].iter().collect(),
        }
    }

    fn spans(&self, range: Range<usize>) -> Vec<Span> {
        let mut spans: Vec<Span> = Vec::new();
        for cell in &self.cells[range] {
            let end = cell.column + cell.width;
            match spans.last_mut() {
                Some(span) if span.row == cell.row => span.columns.end = end,
                _ => spans.push(Span {
                    row: cell.row,
                    columns: cell.column..end,
                }),
            }
        }
        spans
    }

    pub(crate) fn read(terminal: &Terminal, at: Position, shift: f64) -> Result<Option<Self>> {
        let rows = f64::from(terminal.rows()?);
        let columns = f64::from(terminal.cols()?);
        if at.x < 0.0 || at.y < 0.0 || at.x >= columns || at.y >= rows {
            return Ok(None);
        }
        let pointer = cell_at(terminal, at, shift)?;
        let grid = Grid::new(terminal)?;
        let row = pointer.y as i32;
        let place = grid.at(row, pointer.x)?;
        let address = address_of(&place)?;

        let mut first = row;
        while row.abs_diff(first) < MAX_ROWS && grid.at(first, 0)?.row()?.is_wrap_continuation()? {
            first -= 1;
        }
        let mut last = row;
        while row.abs_diff(last) < MAX_ROWS && grid.at(last, 0)?.row()?.is_wrapped()? {
            last += 1;
        }
        let mut text = Vec::new();
        let mut cells = Vec::new();
        for row in first..=last {
            grid.read_row(row, &mut text, &mut cells)?;
        }
        let under_pointer = |cell: &Cell| {
            let columns = cell.column..cell.column + cell.width;
            cell.row == row && columns.contains(&pointer.x)
        };
        let Some(at) = cells.iter().position(under_pointer) else {
            return Ok(None);
        };
        let marked = match address {
            Some(address) => Some(grid.read_marked(row, address)?),
            None => None,
        };
        Ok(Some(Spot {
            text,
            cells,
            at,
            marked,
        }))
    }
}

/// The cells of the terminal, with rows counted from the top of the view.
struct Grid<'a> {
    terminal: &'a Terminal,
    columns: u16,
    rows: i32,
    /// How many rows are above the view.
    above: i64,
}

impl<'a> Grid<'a> {
    fn new(terminal: &'a Terminal) -> Result<Self> {
        let top = terminal.grid_ref(Point::Viewport(PointCoordinate { x: 0, y: 0 }))?;
        let top = terminal.point_from_grid_ref(&top, PointSpace::Screen)?;
        Ok(Grid {
            terminal,
            columns: terminal.cols()?,
            rows: i32::from(terminal.rows()?),
            above: i64::from(top.ok_or(Error::InvalidValue)?.y),
        })
    }

    fn at(&self, row: i32, column: u16) -> Result<GridRef<'a>> {
        let y = u32::try_from(self.above + i64::from(row)).map_err(|_| Error::InvalidValue)?;
        self.terminal
            .grid_ref(Point::Screen(PointCoordinate { x: column, y }))
    }

    fn read_row(&self, row: i32, text: &mut Vec<char>, cells: &mut Vec<Cell>) -> Result<()> {
        // More than enough for the marks on one letter. The rest is not in the name of a file.
        let mut characters = ['\0'; 16];
        for column in 0..self.columns {
            let place = self.at(row, column)?;
            let width = match place.cell()?.wide()? {
                CellWide::Narrow => 1,
                CellWide::Wide => 2,
                CellWide::SpacerTail | CellWide::SpacerHead => continue,
            };
            let count = match place.graphemes(&mut characters) {
                Err(Error::OutOfSpace { .. }) => 1,
                count => count?,
            };
            if count == 0 {
                characters[0] = ' ';
            }
            for character in &characters[..count.max(1)] {
                text.push(*character);
                cells.push(Cell { row, column, width });
            }
        }
        Ok(())
    }

    /// All of a marked link: programs can cut it over several rows without wrapping them.
    fn read_marked(&self, row: i32, address: String) -> Result<Marked> {
        let mut spans = self.marked_spans(row, &address)?;
        for above in (0..row).rev() {
            let more = self.marked_spans(above, &address)?;
            if more.is_empty() {
                break;
            }
            spans.splice(0..0, more);
        }
        for below in row + 1..self.rows {
            let more = self.marked_spans(below, &address)?;
            if more.is_empty() {
                break;
            }
            spans.extend(more);
        }
        let mut text = Vec::new();
        for span in &spans {
            let mut row_text = Vec::new();
            let mut cells = Vec::new();
            self.read_row(span.row, &mut row_text, &mut cells)?;
            for (character, cell) in row_text.iter().zip(&cells) {
                if span.columns.contains(&cell.column) {
                    text.push(*character);
                }
            }
        }
        Ok(Marked {
            address,
            text: text.iter().collect(),
            spans,
        })
    }

    fn marked_spans(&self, row: i32, address: &str) -> Result<Vec<Span>> {
        let mut spans: Vec<Span> = Vec::new();
        if !self.at(row, 0)?.row()?.has_hyperlink()? {
            return Ok(spans);
        }
        for column in 0..self.columns {
            if address_of(&self.at(row, column)?)?.as_deref() != Some(address) {
                continue;
            }
            match spans.last_mut() {
                Some(span) if span.columns.end == column => span.columns.end += 1,
                _ => spans.push(Span {
                    row,
                    columns: column..column + 1,
                }),
            }
        }
        Ok(spans)
    }
}

fn is_part_of_word(character: char) -> bool {
    character.is_alphanumeric() || "/~._-".contains(character)
}

/// The address that the program put on a cell.
fn address_of(place: &GridRef) -> Result<Option<String>> {
    if !place.cell()?.has_hyperlink()? {
        return Ok(None);
    }
    let mut address = vec![0; 256];
    let length = match place.hyperlink_uri(&mut address) {
        Err(Error::OutOfSpace { required }) => {
            address.resize(required, 0);
            place.hyperlink_uri(&mut address)?
        }
        length => length?,
    };
    address.truncate(length);
    Ok(String::from_utf8(address)
        .ok()
        .filter(|address| !address.is_empty()))
}
