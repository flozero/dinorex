//! Places in the whole text of a terminal, with its scrollback.

use ghostty_vt::Terminal;
use ghostty_vt::screen::{CellWide, GridRef};
use ghostty_vt::terminal::{Point, PointCoordinate, PointSpace};

use crate::Result;

/// A cell. Places are in the order of reading.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Place {
    /// Counted from the oldest row.
    pub row: u32,
    pub column: u16,
}

impl Place {
    pub fn new(row: u32, column: u16) -> Self {
        Place { row, column }
    }

    pub fn of(terminal: &Terminal, cell: &GridRef) -> Result<Option<Self>> {
        let point = terminal.point_from_grid_ref(cell, PointSpace::Screen)?;
        Ok(point.map(Self::from))
    }

    pub fn point(self) -> Point {
        Point::Screen(PointCoordinate {
            x: self.column,
            y: self.row,
        })
    }

    pub fn cell(self, terminal: &Terminal) -> Result<GridRef<'_>> {
        terminal.grid_ref(self.point())
    }
}

impl From<PointCoordinate> for Place {
    fn from(point: PointCoordinate) -> Self {
        Place::new(point.y, point.x)
    }
}

/// Which way to look: up to what was written before, or down to what came after.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toward {
    Older,
    Newer,
}

impl Toward {
    pub fn opposite(self) -> Self {
        match self {
            Toward::Older => Toward::Newer,
            Toward::Newer => Toward::Older,
        }
    }
}

/// The column after a cell, which can take two.
pub(crate) fn end_column(cell: &GridRef, column: u16) -> Result<u16> {
    let is_wide = cell.cell()?.wide()? == CellWide::Wide;
    Ok(column + if is_wide { 2 } else { 1 })
}
