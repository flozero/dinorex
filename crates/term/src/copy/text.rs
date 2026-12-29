//! Reads the text of a terminal that stands still, line by line. A line is whole here, with all
//! its wrapped rows.

use std::cell::RefCell;
use std::rc::Rc;

use ghostty_vt::Terminal;
use ghostty_vt::screen::CellWide;

use crate::Result;
use crate::place::Place;

#[derive(Debug, Default)]
pub(crate) struct Line {
    pub first_row: u32,
    pub last_row: u32,
    /// Its characters up to the last one that shows. Marks that combine are left out, and an empty
    /// cell is a space.
    pub cells: Vec<(Place, char)>,
}

impl Line {
    pub fn start(&self) -> Place {
        Place::new(self.first_row, 0)
    }

    pub fn is_blank(&self) -> bool {
        self.cells.is_empty()
    }

    pub fn character(&self, index: usize) -> char {
        self.cells
            .get(index)
            .map_or(' ', |(_, character)| *character)
    }

    /// The character at a place, or the last one before it.
    pub fn index_at(&self, place: Place) -> usize {
        let after = self.cells.partition_point(|(cell, _)| *cell <= place);
        after.saturating_sub(1)
    }

    /// The place of a character, or the start of an empty line.
    pub fn place(&self, index: usize) -> Place {
        let cell = self.cells.get(index).or(self.cells.last());
        cell.map_or(self.start(), |(place, _)| *place)
    }
}

/// The last line that was read: most motions stay in one, and it can be very long.
pub(crate) type LastLine = RefCell<Rc<Line>>;

pub(crate) struct Text<'t> {
    pub terminal: &'t Terminal,
    columns: u16,
    /// The empty rows below the text do not count.
    pub rows: u32,
    last_line: &'t LastLine,
}

impl<'t> Text<'t> {
    pub fn new(terminal: &'t Terminal, rows: u32, last_line: &'t LastLine) -> Result<Self> {
        Ok(Text {
            terminal,
            columns: terminal.cols()?,
            rows,
            last_line,
        })
    }

    /// The line that a row is a part of.
    pub fn line(&self, row: u32) -> Result<Rc<Line>> {
        let known = self.last_line.borrow().clone();
        let is_known = !known.is_blank() && (known.first_row..=known.last_row).contains(&row);
        if is_known {
            return Ok(known);
        }
        let line = Rc::new(self.read(row)?);
        self.last_line.replace(line.clone());
        Ok(line)
    }

    fn read(&self, row: u32) -> Result<Line> {
        let mut first_row = row;
        while first_row > 0 && self.is_wrapped(first_row - 1)? {
            first_row -= 1;
        }
        let mut last_row = row;
        while last_row + 1 < self.rows && self.is_wrapped(last_row)? {
            last_row += 1;
        }
        let mut cells = Vec::new();
        for row in first_row..=last_row {
            self.read_row(row, &mut cells)?;
        }
        let is_seen = |(_, character): &(Place, char)| !character.is_whitespace();
        cells.truncate(cells.iter().rposition(is_seen).map_or(0, |last| last + 1));
        Ok(Line {
            first_row,
            last_row,
            cells,
        })
    }

    fn read_row(&self, row: u32, cells: &mut Vec<(Place, char)>) -> Result<()> {
        for column in 0..self.columns {
            let place = Place::new(row, column);
            let cell = place.cell(self.terminal)?.cell()?;
            if matches!(cell.wide()?, CellWide::Narrow | CellWide::Wide) {
                let character = match cell.has_text()? {
                    true => char::from_u32(cell.codepoint()?).unwrap_or(' '),
                    false => ' ',
                };
                cells.push((place, character));
            }
        }
        Ok(())
    }

    fn is_wrapped(&self, row: u32) -> Result<bool> {
        Place::new(row, 0).cell(self.terminal)?.row()?.is_wrapped()
    }

    pub fn next_line(&self, line: &Line) -> Result<Option<Rc<Line>>> {
        let row = line.last_row + 1;
        (row < self.rows).then(|| self.line(row)).transpose()
    }

    pub fn previous_line(&self, line: &Line) -> Result<Option<Rc<Line>>> {
        let row = line.first_row.checked_sub(1);
        row.map(|row| self.line(row)).transpose()
    }

    /// The character at a place or the last one before it, in the row if it has one.
    pub fn nearest(&self, row: u32, column: u16) -> Result<Place> {
        let row = row.min(self.rows - 1);
        let line = self.line(row)?;
        let place = line.place(line.index_at(Place::new(row, column)));
        // A wide character that did not fit leaves an empty cell at the end of the row before.
        Ok(if place.row == row {
            place
        } else {
            Place::new(row, 0)
        })
    }
}

/// Where the program's cursor is.
pub(crate) fn program_cursor(terminal: &Terminal) -> Result<Place> {
    let active = terminal.total_rows()? as u32 - u32::from(terminal.rows()?);
    let row = active + u32::from(terminal.cursor_y()?);
    Ok(Place::new(row, terminal.cursor_x()?))
}

/// How many rows there are up to the last text, or to the program's cursor if it is lower.
pub(crate) fn rows_with_text(terminal: &Terminal) -> Result<u32> {
    let total = terminal.total_rows()? as u32;
    let last_line = LastLine::default();
    let text = Text::new(terminal, total, &last_line)?;
    let cursor = program_cursor(terminal)?.row;
    for row in (cursor + 1..total).rev() {
        if !text.line(row)?.is_blank() {
            return Ok(row + 1);
        }
    }
    Ok(cursor + 1)
}
