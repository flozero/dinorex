//! Copy mode: a cursor that the keyboard moves through the text, to select and copy it.
//!
//! It works on a copy of the terminal, which stands still while the program goes on. So nothing
//! that arrives moves what the user reads, even in a program that draws the whole screen again, and
//! leaving the mode shows the terminal where it was.

mod motion;
mod text;

use std::sync::Arc;

use ghostty_vt::selection::Selection as Range;
use ghostty_vt::terminal::PointSpace;
use rex_client::StreamSize;

pub use motion::{CharacterSearch, Motion};

use crate::Result;
use crate::frame::{Cursor, CursorShape, Frame};
use crate::modes::MouseReports;
use crate::place::{Place, Toward, end_column};
use crate::router::Situation;
use crate::screen::{Screen, ScrollTo};
use crate::search::Start;
use text::{LastLine, Text, program_cursor, rows_with_text};

/// What copy mode shows, besides the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Copying {
    /// Where the cursor is, counted from 1, with the scrollback.
    pub line: u32,
    pub column: u16,
    pub selecting: Option<Selecting>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Selecting {
    Characters,
    /// Whole lines, with their wrapped rows.
    Lines,
    /// The rectangle between two corners.
    Block,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum CopyAction {
    Go {
        motion: Motion,
        count: Option<u32>,
        select: bool,
    },
    Select(Selecting),
    SwapEnds,
    SelectLineEnd,
}

pub(crate) struct CopyMode {
    pub screen: Screen,
    /// The rows up to the end of the text.
    rows: u32,
    cursor: Place,
    /// The column to come back to when the cursor goes through a shorter line.
    column: u16,
    selection: Option<Selection>,
    last_line: LastLine,
}

/// From here to the cursor.
#[derive(Clone, Copy)]
struct Selection {
    anchor: Place,
    selecting: Selecting,
    /// Shift and a motion started it: a motion without shift ends it.
    by_motion: bool,
}

/// After the end of any line.
const LINE_END: u16 = u16::MAX;

impl CopyMode {
    pub fn new(live: &Screen) -> Result<Self> {
        let screen = live.standing_copy()?;
        let rows = rows_with_text(&screen.terminal)?;
        let mut copy = CopyMode {
            screen,
            rows,
            cursor: Place::default(),
            column: 0,
            selection: None,
            last_line: LastLine::default(),
        };
        // The cursor of the program, or the last row when the view is above it.
        let (_, last) = copy.rows_in_view()?;
        let start = program_cursor(&copy.screen.terminal)?;
        copy.put(match start.row <= last {
            true => start,
            false => Place::new(last, 0),
        })?;
        Ok(copy)
    }

    fn text(&self) -> Result<Text<'_>> {
        Text::new(&self.screen.terminal, self.rows, &self.last_line)
    }

    /// The first and the last row that are whole in the view, up to the end of the text.
    fn rows_in_view(&self) -> Result<(u32, u32)> {
        let top = self.screen.top();
        let rows = f64::from(self.screen.terminal.rows()?);
        let (first, end) = (top.ceil() as u32, (top + rows).floor() as u32);
        let last_text = self.rows - 1;
        Ok((first.min(last_text), (end - 1).min(last_text)))
    }

    pub fn frame(&mut self) -> Result<Frame> {
        let mut frame = self.screen.frame()?;
        frame.copying = Some(Copying {
            line: self.cursor.row + 1,
            column: self.cursor.column + 1,
            selecting: self.selection.map(|selection| selection.selecting),
        });
        // The program does not get the mouse here.
        frame.modes.mouse = MouseReports::None;
        frame.modes.wheel_is_arrows = false;
        frame.cursor = None;
        let first = self.screen.top().floor() as u32;
        let cell = self.cursor.cell(&self.screen.terminal)?;
        if let Some(row) = self.cursor.row.checked_sub(first)
            && (row as usize) < frame.lines.len()
        {
            frame.cursor = Some(Cursor {
                column: self.cursor.column,
                row: row as u16,
                wide: end_column(&cell, 0)? == 2,
                shape: CursorShape::Block,
                blinking: false,
            });
        }
        Ok(frame)
    }

    pub fn situation(&self) -> Result<Situation> {
        let mut now = self.screen.situation()?;
        now.modes.mouse = MouseReports::None;
        now.modes.wheel_is_arrows = false;
        Ok(now)
    }

    pub fn act(&mut self, action: CopyAction) -> Result<()> {
        match action {
            CopyAction::Go {
                motion,
                count,
                select,
            } => self.go(motion, count, select),
            CopyAction::Select(selecting) => self.select(selecting),
            CopyAction::SwapEnds => self.swap_ends(),
            CopyAction::SelectLineEnd => self.select_line_end(),
        }
    }

    pub fn jump_to_prompt(&mut self, toward: Toward) -> Result<()> {
        let motion = match toward {
            Toward::Older => Motion::PreviousPrompt,
            Toward::Newer => Motion::NextPrompt,
        };
        self.go(motion, None, false)
    }

    /// Moves the cursor. With `select`, it selects from where the cursor was.
    fn go(&mut self, motion: Motion, count: Option<u32>, select: bool) -> Result<()> {
        self.keep_or_drop_selection(select);
        let times = count.unwrap_or(1).max(1);
        let scrolls = f64::from(times);
        let scroll = match motion {
            Motion::HalfPageUp => Some(ScrollTo::Pages(-0.5 * scrolls)),
            Motion::HalfPageDown => Some(ScrollTo::Pages(0.5 * scrolls)),
            Motion::PageUp => Some(ScrollTo::Pages(-scrolls)),
            Motion::PageDown => Some(ScrollTo::Pages(scrolls)),
            Motion::ScrollUp => Some(ScrollTo::Lines(-scrolls)),
            Motion::ScrollDown => Some(ScrollTo::Lines(scrolls)),
            _ => None,
        };
        if let Some(to) = scroll {
            return self.scroll(to);
        }
        let (first, last) = self.rows_in_view()?;
        let text = self.text()?;
        let from = self.cursor;
        let steps = times - 1;
        let place = match motion {
            Motion::Up => text.nearest(from.row.saturating_sub(times), self.column)?,
            Motion::Down => text.nearest(from.row.saturating_add(times), self.column)?,
            Motion::ScreenTop => text.nearest((first + steps).min(last), 0)?,
            Motion::ScreenMiddle => text.nearest(first + (last - first) / 2, 0)?,
            Motion::ScreenBottom => text.nearest(last.saturating_sub(steps).max(first), 0)?,
            Motion::HistoryTop => text.nearest(count.map_or(0, |_| steps), 0)?,
            Motion::HistoryBottom => text.nearest(count.map_or(u32::MAX, |_| steps), 0)?,
            Motion::ParagraphBackward => motion::paragraph(&text, from, Toward::Older, times)?,
            Motion::ParagraphForward => motion::paragraph(&text, from, Toward::Newer, times)?,
            Motion::MatchingBracket => motion::bracket(&text, from)?,
            Motion::PreviousPrompt => motion::prompt(&text, from, Toward::Older, times)?,
            Motion::NextPrompt => motion::prompt(&text, from, Toward::Newer, times)?,
            Motion::WordForward
            | Motion::WordBackward
            | Motion::WordEnd
            | Motion::BigWordForward
            | Motion::BigWordBackward
            | Motion::BigWordEnd => motion::words(&text, from, motion, times)?,
            _ => motion::in_line(&text, from, motion, times)?,
        };
        let column = match motion {
            Motion::Up | Motion::Down => self.column,
            Motion::LineEnd => LINE_END,
            _ => place.column,
        };
        self.cursor = place;
        self.column = column;
        self.show_cursor()?;
        self.select_to_cursor()
    }

    fn keep_or_drop_selection(&mut self, select: bool) {
        match self.selection {
            Some(selection) if selection.by_motion && !select => self.selection = None,
            None if select => {
                self.selection = Some(Selection {
                    anchor: self.cursor,
                    selecting: Selecting::Characters,
                    by_motion: true,
                });
            }
            _ => {}
        }
    }

    /// Moves the view. By pages, the cursor goes with it, or alone at the end of the text. Else it
    /// stays on its text while that is in view.
    pub fn scroll(&mut self, to: ScrollTo) -> Result<()> {
        self.screen.scroll(to)?;
        let page = f64::from(self.screen.terminal.rows()?);
        let moved = match to {
            ScrollTo::Lines(_) | ScrollTo::Row(_) => 0.0,
            ScrollTo::Pages(pages) => pages * page,
            ScrollTo::Top => f64::NEG_INFINITY,
            ScrollTo::Bottom => f64::INFINITY,
        };
        // A cast keeps what is too large or too small at the limit.
        let row = (f64::from(self.cursor.row) + moved).round() as u32;
        let (first, last) = self.rows_in_view()?;
        let row = row.clamp(first, last);
        if row != self.cursor.row {
            self.cursor = self.text()?.nearest(row, self.column)?;
        }
        self.select_to_cursor()
    }

    /// Puts the cursor on the text near a place.
    fn put(&mut self, place: Place) -> Result<()> {
        self.cursor = self.text()?.nearest(place.row, place.column)?;
        self.column = self.cursor.column;
        Ok(())
    }

    /// Scrolls just enough to see the cursor.
    fn show_cursor(&mut self) -> Result<()> {
        let top = self.screen.top();
        let rows = f64::from(self.screen.terminal.rows()?);
        let row = f64::from(self.cursor.row);
        if row < top {
            self.screen.scroll(ScrollTo::Row(row))?;
        } else if row + 1.0 > top + rows {
            self.screen.scroll(ScrollTo::Row(row + 1.0 - rows))?;
        }
        Ok(())
    }

    /// Starts a selection at the cursor, changes its kind, or ends it if it is of this kind.
    fn select(&mut self, selecting: Selecting) -> Result<()> {
        self.selection = match self.selection {
            Some(selection) if selection.selecting == selecting => None,
            selection => Some(Selection {
                anchor: selection.map_or(self.cursor, |selection| selection.anchor),
                selecting,
                by_motion: false,
            }),
        };
        self.select_to_cursor()
    }

    fn swap_ends(&mut self) -> Result<()> {
        if let Some(selection) = &mut self.selection {
            std::mem::swap(&mut selection.anchor, &mut self.cursor);
            self.column = self.cursor.column;
        }
        self.show_cursor()
    }

    /// Tells Ghostty what is selected: it draws it and gives its text.
    fn select_to_cursor(&mut self) -> Result<()> {
        let terminal = &self.screen.terminal;
        let Some(selection) = self.selection else {
            terminal.set_selection(None)?;
            return Ok(());
        };
        let (mut start, mut end) = (selection.anchor, self.cursor);
        if selection.selecting != Selecting::Block && end < start {
            std::mem::swap(&mut start, &mut end);
        }
        if selection.selecting == Selecting::Lines {
            let text = self.text()?;
            start = text.line(start.row)?.start();
            end = Place::new(text.line(end.row)?.last_row, terminal.cols()? - 1);
        }
        self.set_selection(start, end, selection.selecting == Selecting::Block)
    }

    fn set_selection(&self, start: Place, end: Place, block: bool) -> Result<()> {
        let terminal = &self.screen.terminal;
        let range = Range::new(start.cell(terminal)?, end.cell(terminal)?, block);
        terminal.set_selection(Some(&range))?;
        Ok(())
    }

    /// Selects from the cursor to the end of its line.
    fn select_line_end(&mut self) -> Result<()> {
        let line = self.text()?.line(self.cursor.row)?;
        if line.is_blank() {
            return self.screen.terminal.set_selection(None).map(drop);
        }
        self.set_selection(self.cursor, line.place(usize::MAX), false)
    }

    /// Does something with the mouse on the terminal. The keyboard then goes on from there.
    pub fn with_mouse(&mut self, act: impl FnOnce(&mut Screen) -> Result<()>) -> Result<()> {
        act(&mut self.screen)?;
        let terminal = &self.screen.terminal;
        let ends = match terminal.selection()? {
            Some(range) => Place::of(terminal, &range.start())?
                .zip(Place::of(terminal, &range.end())?)
                .map(|ends| (ends, range.is_rectangle())),
            None => None,
        };
        let Some(((anchor, cursor), block)) = ends else {
            self.selection = None;
            return Ok(());
        };
        let selecting = match block {
            true => Selecting::Block,
            false => Selecting::Characters,
        };
        self.selection = Some(Selection {
            anchor,
            selecting,
            by_motion: false,
        });
        self.cursor = cursor;
        self.column = cursor.column;
        Ok(())
    }

    /// The mouse was pressed on this cell of the view.
    pub fn point_at(&mut self, row: u32, column: u16) -> Result<()> {
        let first = self.screen.top().floor() as u32;
        self.put(Place::new(first + row, column))
    }

    pub fn search(&mut self, text: &Arc<str>) -> Result<()> {
        self.screen.start_search(text, Start::Unchosen)
    }

    pub fn go_to_match(&self, toward: Toward) {
        self.screen.go_to_match(Some(self.cursor), toward);
    }

    /// The search found where to go.
    pub fn arrive(&mut self, (first, last): (Place, Place)) -> Result<()> {
        self.keep_or_drop_selection(false);
        self.cursor = first;
        self.column = first.column;
        self.screen.show_rows(first.row, last.row)?;
        self.select_to_cursor()
    }

    pub fn resize(&mut self, size: &StreamSize) -> Result<()> {
        let terminal = &self.screen.terminal;
        let anchor = self
            .selection
            .map_or(self.cursor, |selection| selection.anchor);
        let cursor = terminal.track_grid_ref(self.cursor.point())?;
        let anchor = terminal.track_grid_ref(anchor.point())?;
        self.screen.resize(size)?;
        self.last_line = LastLine::default();
        self.rows = rows_with_text(&self.screen.terminal)?;
        let cursor = cursor.point(PointSpace::Screen)?;
        self.put(cursor.map_or(self.cursor, Place::from))?;
        match (&mut self.selection, anchor.point(PointSpace::Screen)?) {
            (Some(selection), Some(anchor)) => selection.anchor = anchor.into(),
            _ => self.selection = None,
        }
        self.show_cursor()?;
        self.select_to_cursor()
    }
}
