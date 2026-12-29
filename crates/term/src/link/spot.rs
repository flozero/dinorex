//! Reads the text around a cell.

use std::ops::Range;
use std::path::Path;

use ghostty_vt::screen::{CellWide, GridRef};
use ghostty_vt::terminal::{Point, PointCoordinate, PointSpace};
use ghostty_vt::{Error, Terminal};

use super::{Link, Span, Target, file, web};
use crate::selection::{Position, cell_at};
use crate::{Result, folder};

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
    /// The link here, if any. `folder` is where the names of files start: the folder of the shell.
    /// Give `None` when the program shows the files of another machine or a container: then only
    /// addresses are links.
    pub fn link(&self, folder: Option<&Path>) -> Option<Link> {
        if let Some(marked) = &self.marked {
            let is_file = marked.address.starts_with("file:");
            let target = match folder {
                _ if !is_file => Target::Address(marked.address.clone()),
                None => return None,
                Some(_) => Target::File {
                    path: folder::on_this_machine(&marked.address)?,
                    line: None,
                    column: None,
                },
            };
            return Some(Link {
                target,
                text: marked.text.clone(),
                spans: marked.spans.clone(),
            });
        }
        if let Some(link) = self.web_address() {
            return Some(link);
        }
        let found = file::find(&self.text, self.at, folder?)?;
        Some(self.build(found.range, found.target))
    }

    pub(crate) fn web_address(&self) -> Option<Link> {
        let range = web::find(&self.text, self.at)?;
        let address = self.text[range.clone()].iter().collect();
        Some(self.build(range, Target::Address(address)))
    }

    fn build(&self, range: Range<usize>, target: Target) -> Link {
        let mut spans: Vec<Span> = Vec::new();
        for cell in &self.cells[range.clone()] {
            let end = cell.column + cell.width;
            match spans.last_mut() {
                Some(span) if span.row == cell.row => span.columns.end = end,
                _ => spans.push(Span {
                    row: cell.row,
                    columns: cell.column..end,
                }),
            }
        }
        Link {
            target,
            text: self.text[range].iter().collect(),
            spans,
        }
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
