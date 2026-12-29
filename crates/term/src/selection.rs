//! Selects text with the mouse. Ghostty has the rules: 60% of a cell, words, lines, blocks.

use std::time::Duration;

use ghostty_vt::Terminal;
use ghostty_vt::selection::FormatOptions;
use ghostty_vt::selection::gesture::{
    Autoscroll, AutoscrollTickEvent, DragEvent, Geometry, Gesture, PressEvent, ReleaseEvent,
};
use ghostty_vt::terminal::{Point, PointCoordinate};

use crate::Result;

/// A second press this soon, on the same place, selects a word. A third one selects the line.
const REPEAT: Duration = Duration::from_millis(500);
/// Ghostty wants whole pixels. The real size of a cell does not matter to it, so we pick one.
const CELL: f64 = 100.0;
/// How close to the top or the bottom a drag scrolls, in cells. The pointer cannot leave a window
/// that touches the edge of the display.
const EDGE: f64 = 0.1;

/// A place on the drawn grid, in cells from its top left. The middle of the first cell is
/// (0.5, 0.5). It can be outside the grid.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Position {
    pub x: f64,
    pub y: f64,
}

pub(crate) struct Selector {
    gesture: Gesture,
    press: PressEvent,
    drag: DragEvent,
    release: ReleaseEvent,
    tick: AutoscrollTickEvent,
    last_press: Option<Duration>,
    /// The button is down: where the pointer is, and if it selects a block.
    held: Option<(Position, bool)>,
}

impl Selector {
    pub fn new() -> Result<Self> {
        Ok(Selector {
            gesture: Gesture::new()?,
            press: PressEvent::new()?,
            drag: DragEvent::new()?,
            release: ReleaseEvent::new()?,
            tick: AutoscrollTickEvent::new()?,
            last_press: None,
            held: None,
        })
    }

    /// `now` is a time on any clock that only goes forward. `shift` is the part of the first row
    /// that is above the view. Returns how many presses came in a row.
    pub fn press(
        &mut self,
        terminal: &Terminal,
        at: Position,
        shift: f64,
        press: Press,
        now: Duration,
    ) -> Result<u8> {
        self.held = Some((at, press.block));
        let repeated = self
            .last_press
            .is_some_and(|before| now.saturating_sub(before) <= REPEAT);
        let can_extend = terminal.selection()?.is_some() && self.gesture.click_count(terminal)? > 0;
        if press.extend && can_extend && !repeated {
            self.drag(terminal, at, shift, press.block)?;
            return Ok(1);
        }
        self.last_press = Some(now);
        let cell = cell_at(terminal, at, shift)?;
        self.press
            .set_position(at.x * CELL, at.y * CELL)?
            .set_repeat_distance(CELL)?
            .set_repeat_interval(REPEAT)?
            .set_time(now)?;
        let place = terminal.grid_ref(Point::Viewport(cell))?;
        let selection = self.press.apply(&mut self.gesture, terminal, place)?;
        terminal.set_selection(selection.as_ref())?;
        self.gesture.click_count(terminal)
    }

    pub fn drag(
        &mut self,
        terminal: &Terminal,
        at: Position,
        shift: f64,
        block: bool,
    ) -> Result<()> {
        if self.held.is_none() {
            return Ok(());
        }
        self.held = Some((at, block));
        let cell = cell_at(terminal, at, shift)?;
        let place = terminal.grid_ref(Point::Viewport(cell))?;
        self.drag
            .set_position(at.x * CELL, height_for_gesture(terminal, at)?)?
            .set_rectangle(block)?;
        let geometry = geometry(terminal)?;
        let selection = self
            .drag
            .apply(&mut self.gesture, terminal, place, geometry)?;
        terminal.set_selection(selection.as_ref())?;
        Ok(())
    }

    pub fn release(&mut self, terminal: &Terminal, at: Position, shift: f64) -> Result<()> {
        if self.held.take().is_some() {
            let cell = cell_at(terminal, at, shift)?;
            let place = terminal.grid_ref(Point::Viewport(cell))?;
            self.release
                .apply(&mut self.gesture, terminal, Some(place))?;
        }
        Ok(())
    }

    /// Whether the pointer is held above or below the grid: then call `scroll` again and again.
    pub fn wants_scroll(&self, terminal: &Terminal) -> bool {
        let direction = self.gesture.autoscroll(terminal);
        self.held.is_some() && !matches!(direction, Ok(Autoscroll::None) | Err(_))
    }

    /// Scrolls by one row and selects up to the pointer.
    pub fn scroll(&mut self, terminal: &Terminal) -> Result<()> {
        let Some((at, block)) = self.held else {
            return Ok(());
        };
        let cell = cell_at(terminal, at, 0.0)?;
        self.tick
            .set_position(at.x * CELL, height_for_gesture(terminal, at)?)?
            .set_rectangle(block)?;
        let geometry = geometry(terminal)?;
        let selection = self
            .tick
            .apply(&mut self.gesture, terminal, cell, geometry)?;
        if selection.is_some() {
            terminal.set_selection(selection.as_ref())?;
        }
        Ok(())
    }

    /// Removes the selection. The next press is a first one.
    pub fn clear(&mut self, terminal: &Terminal) -> Result<()> {
        terminal.set_selection(None)?;
        self.held = None;
        self.gesture.reset(terminal);
        Ok(())
    }
}

/// How a press starts a selection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Press {
    /// Move the end of the selection there is, instead of a new one.
    pub extend: bool,
    pub block: bool,
}

/// The text to copy: wrapped lines are whole again, without the spaces at their end.
pub(crate) fn selected_text(terminal: &Terminal) -> Result<Option<String>> {
    let options = FormatOptions::new().with_unwrap(true).with_trim(true);
    let text = terminal.format_selection_alloc(options)?;
    Ok(text.map(|text| String::from_utf8_lossy(&text).into_owned()))
}

/// The cell of the view under a position, or the nearest one.
pub(crate) fn cell_at(terminal: &Terminal, at: Position, shift: f64) -> Result<PointCoordinate> {
    // A cast from a negative number gives 0.
    let x = (at.x as u16).min(terminal.cols()? - 1);
    let y = ((at.y + shift) as u32).min(u32::from(terminal.rows()? - 1));
    Ok(PointCoordinate { x, y })
}

/// The height of a drag. Ghostty scrolls when it is outside the grid, and we want it a bit before.
fn height_for_gesture(terminal: &Terminal, at: Position) -> Result<f64> {
    let rows = f64::from(terminal.rows()?);
    if at.y <= EDGE {
        return Ok(0.0);
    }
    if at.y >= rows - EDGE {
        return Ok(rows * CELL);
    }
    Ok(at.y * CELL)
}

fn geometry(terminal: &Terminal) -> Result<Geometry> {
    Ok(Geometry {
        columns: u32::from(terminal.cols()?),
        cell_width: CELL as u32,
        padding_left: 0,
        screen_height: u32::from(terminal.rows()?) * CELL as u32,
    })
}
