//! Turns the state of a terminal into a frame, and reads again only the rows that changed.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use ghostty_vt::render::{CellIterator, Dirty, Overscan, RowIterator, Snapshot};
use ghostty_vt::{RenderState, Terminal};

use crate::frame::{Colors, Cursor, Frame, Line, Scroll};
use crate::image::ImageReader;
use crate::modes::Modes;
use crate::row::{Row, RowReader};
use crate::search::Searcher;
use crate::{Result, folder};

pub(crate) struct Painter {
    /// The last picture taken. Its status is not known here.
    pub frame: Frame,
    /// How far the view is past the start of its first row, from 0 to 1.
    pub shift: f64,
    /// The size of a cell in the pixels of the terminal.
    pub cell: (u32, u32),
    /// Here, so that its marks are always the ones of the frame.
    pub search: Searcher,
    render: RenderState,
    rows: RowIterator,
    cells: CellIterator,
    reader: RowReader,
    images: ImageReader,
    image_generation: u64,
    folder: String,
}

impl Painter {
    pub fn new(terminal: &Terminal, cell: (u32, u32)) -> Result<Self> {
        Ok(Painter {
            frame: Frame::default(),
            shift: 0.0,
            cell,
            search: Searcher::new(terminal)?,
            render: RenderState::new()?,
            rows: RowIterator::new()?,
            cells: CellIterator::new()?,
            reader: RowReader::default(),
            images: ImageReader::new()?,
            image_generation: 0,
            folder: String::new(),
        })
    }

    pub fn capture(&mut self, terminal: &Terminal) -> Result<()> {
        if terminal.is_viewport_active()? {
            self.shift = 0.0;
        }
        self.render.set_overscan(Overscan {
            above: 0,
            below: if self.shift > 0.0 { 1 } else { 0 },
        })?;
        let snapshot = self.render.update(terminal)?;
        let colors = snapshot.colors()?;
        let frame = &mut self.frame;

        let mut known = HashMap::new();
        for line in &frame.lines {
            known.insert(line.row.key, line.row.clone());
        }
        let everything = snapshot.dirty()? == Dirty::Full;
        let mut before = std::mem::take(&mut frame.lines).into_iter();
        let mut rows = self.rows.update(&snapshot)?;
        while let Some(row) = rows.next() {
            let selected = row.selection()?.map(|at| at.start_x..at.end_x + 1);
            let content = match before.next() {
                Some(line) if !everything && !row.dirty()? => line.row,
                _ => {
                    let mut cells = self.cells.update(row)?;
                    self.reader.read(&mut cells, &colors)?;
                    known_or_new(&self.reader, &known)
                }
            };
            frame.lines.push(Line {
                id: row.id()?,
                row: content,
                selected,
                matches: Vec::new(),
            });
        }

        frame.columns = snapshot.cols()?;
        frame.rows = snapshot.rows()?;
        frame.colors = Colors {
            foreground: colors.foreground,
            background: colors.background,
            cursor: colors.cursor,
        };
        frame.cursor = read_cursor(&snapshot, &frame.lines)?;
        self.search
            .mark(terminal, frame.columns, &mut frame.lines)?;
        frame.found = self.search.found().cloned();
        let image_generation = snapshot.image_placements_generation()?;
        if image_generation != self.image_generation {
            frame.images = self.images.read(terminal, &snapshot, self.cell)?;
            self.image_generation = image_generation;
        }
        snapshot.clean()?;

        let bar = terminal.scrollbar()?;
        frame.scroll = Scroll {
            total: bar.total,
            top: bar.offset as f64 + self.shift,
            visible: bar.len,
        };
        frame.has_selection = terminal.selection()?.is_some();
        frame.modes = Modes::read(terminal)?;
        // A title that is not UTF-8 is an error here: then the old one stays.
        if let Ok(title) = terminal.title()
            && *title != *frame.title
        {
            frame.title = title.into();
        }
        if let Ok(address) = terminal.pwd()
            && address != self.folder
        {
            self.folder = address.to_owned();
            frame.folder = folder::on_this_machine(address).map(Arc::<Path>::from);
        }
        Ok(())
    }
}

fn known_or_new(reader: &RowReader, known: &HashMap<u64, Arc<Row>>) -> Arc<Row> {
    let key = reader.key();
    match known.get(&key) {
        Some(row) => row.clone(),
        None => Arc::new(reader.row(key)),
    }
}

fn read_cursor(snapshot: &Snapshot, lines: &[Line]) -> Result<Option<Cursor>> {
    let cursor = snapshot.cursor()?;
    let Some(at) = cursor.viewport else {
        return Ok(None);
    };
    if !cursor.visible {
        return Ok(None);
    }
    let column = if at.at_wide_tail { at.x - 1 } else { at.x };
    let cells = &lines[usize::from(at.y)].row.cells;
    let wide = cells
        .binary_search_by_key(&column, |cell| cell.column)
        .is_ok_and(|index| cells[index].wide);
    Ok(Some(Cursor {
        column,
        row: at.y,
        wide,
        shape: cursor.visual_style,
        blinking: cursor.blinking,
    }))
}
