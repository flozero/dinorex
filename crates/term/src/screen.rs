//! One terminal: Ghostty's state, the view on it and the selection. No thread and no clock here.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ghostty_vt::kitty::graphics::{RustPngDecoder, set_png_decoder};
use ghostty_vt::snapshot::Decoder;
use ghostty_vt::terminal::{
    ClipboardWritePolicy, CompressionMode, CompressionResult, CursorStyle, Event, Mode, Point,
    PointCoordinate, ScrollViewport,
};
use ghostty_vt::{Terminal, TerminalOptions};
use rex_client::{StreamSize, StreamTheme};

use crate::frame::{CursorShape, Frame};
use crate::link::Spot;
use crate::modes::Modes;
use crate::painter::Painter;
use crate::place::{Place, Toward};
use crate::prompts::next_prompt;
use crate::router::Situation;
use crate::search::{Progress, Start};
use crate::selection::{Position, Press, Selector, selected_text};
use crate::{Result, theme};

/// Used until the server knows the size of a cell. Images need one.
const CELL_SIZE: (u32, u32) = (10, 20);
/// Ghostty's own app allows as much. The images of a snapshot have a lower limit, see `lib.rs`.
const IMAGE_MEMORY: u64 = 320_000_000;

/// How the cursor looks when the program does not say.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CursorDefaults {
    /// `None`: a block.
    pub shape: Option<CursorShape>,
    /// `None`: as the program asks.
    pub blinking: Option<bool>,
}

/// Where to move the view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScrollTo {
    /// Rows from here, up if negative. A part of a row is fine.
    Lines(f64),
    /// Views from here, up if negative.
    Pages(f64),
    Top,
    Bottom,
    /// This many rows from the top, as in [`Scroll::top`](crate::Scroll::top).
    Row(f64),
}

pub struct Screen {
    pub(crate) terminal: Terminal,
    /// Shared with the callback that takes a picture when the program starts to draw.
    painter: Rc<RefCell<Painter>>,
    /// Whether that callback must take one.
    wants_picture: Rc<Cell<bool>>,
    selector: Selector,
}

impl Screen {
    /// Packs a small part of the history that is not on screen. Says whether there is more to do.
    pub fn pack(&mut self) -> Result<bool> {
        let done = self.terminal.compress(CompressionMode::Incremental)?;
        Ok(done == CompressionResult::Pending)
    }

    pub fn new(columns: u16, rows: u16) -> Result<Self> {
        let options = TerminalOptions {
            cols: columns,
            rows,
            ..TerminalOptions::default()
        };
        Self::with(Terminal::new(options)?)
    }

    /// A screen as the server sent it.
    pub fn from_snapshot(snapshot: &[u8]) -> Result<Self> {
        // The decoder is kept for each thread.
        set_png_decoder(Some(Box::new(RustPngDecoder::new())))?;
        Self::with(Decoder::from_slice(snapshot).decode()?)
    }

    /// The whole state, as the server sends it. For tests and measures.
    pub fn snapshot(&self) -> Result<Vec<u8>> {
        Ok(ghostty_vt::snapshot::encode(&self.terminal)?.to_vec())
    }

    fn with(mut terminal: Terminal) -> Result<Self> {
        set_png_decoder(Some(Box::new(RustPngDecoder::new())))?;
        // The server puts the files of images in the output. A name that is still there could come
        // from another machine, and must not make us read our own files.
        terminal
            .set_kitty_image_storage_limit(IMAGE_MEMORY)?
            .set_kitty_image_from_file_allowed(false)?
            .set_kitty_image_temp_file_dir(None)?
            .set_kitty_image_from_shared_mem_allowed(false)?;
        // The server tells about the clipboard.
        terminal.set_clipboard_write_policy(ClipboardWritePolicy::Deny);
        theme::set_missing(&mut terminal)?;

        let (columns, rows) = (terminal.cols()?, terminal.rows()?);
        let mut cell = (
            terminal.width_px()? / u32::from(columns),
            terminal.height_px()? / u32::from(rows),
        );
        if cell.0 == 0 || cell.1 == 0 {
            cell = CELL_SIZE;
            terminal.resize(columns, rows, cell.0, cell.1)?;
        }

        let painter = Rc::new(RefCell::new(Painter::new(&terminal, cell)?));
        let wants_picture = Rc::new(Cell::new(true));
        let (on_hold, wanted) = (painter.clone(), wants_picture.clone());
        // A program that uses synchronized output finished a frame, and starts the next one.
        terminal.set_render_hold(Some(Box::new(move |terminal, held| {
            if held
                && wanted.take()
                && let Err(error) = on_hold.borrow_mut().capture(terminal)
            {
                log::warn!("a finished frame was not read: {error}");
            }
        })));
        Ok(Screen {
            terminal,
            painter,
            wants_picture,
            selector: Selector::new()?,
        })
    }

    /// Applies what the program wrote. Returns true if it started a synchronized frame.
    pub fn write(&mut self, bytes: &[u8]) -> bool {
        self.write_and_look(bytes, true)
    }

    /// The same. With `look`, it keeps a picture of the screen where the first synchronized frame
    /// starts, to show it while the program draws. That reads the whole screen: say false when
    /// nobody would see it.
    pub(crate) fn write_and_look(&mut self, bytes: &[u8], look: bool) -> bool {
        self.wants_picture.set(look);
        self.terminal.vt_write(bytes);
        self.painter.borrow_mut().search.output_came();
        // The server answers the program and tells about titles and bells: the rest is dropped.
        let mut held = false;
        for event in self.terminal.events() {
            held |= event == Event::RenderHold(true);
        }
        held
    }

    pub fn resize(&mut self, size: &StreamSize) -> Result<()> {
        let mut cell = (size.cell_width_px, size.cell_height_px);
        if cell.0 == 0 || cell.1 == 0 {
            cell = CELL_SIZE;
        }
        let mut painter = self.painter.borrow_mut();
        painter.cell = cell;
        painter.search.output_came();
        drop(painter);
        self.terminal.resize(size.cols, size.rows, cell.0, cell.1)
    }

    pub fn set_theme(&mut self, theme: &StreamTheme) -> Result<()> {
        theme::apply(&mut self.terminal, theme)
    }

    pub fn set_cursor_defaults(&mut self, defaults: CursorDefaults) -> Result<()> {
        let shape = defaults.shape.map(|shape| match shape {
            CursorShape::Bar => CursorStyle::Bar,
            CursorShape::Underline => CursorStyle::Underline,
            CursorShape::BlockHollow => CursorStyle::BlockHollow,
            _ => CursorStyle::Block,
        });
        self.terminal.set_default_cursor_style(shape)?;
        self.terminal.set_default_cursor_blink(defaults.blinking)?;
        Ok(())
    }

    /// True while the program draws a frame that must not be seen yet.
    pub fn is_held(&self) -> bool {
        self.terminal.mode(Mode::SYNC_OUTPUT).unwrap_or(false)
    }

    /// For a program that never finishes its frame.
    pub fn stop_hold(&mut self) -> Result<()> {
        self.terminal.set_mode(Mode::SYNC_OUTPUT, false)?;
        Ok(())
    }

    /// The screen now. While the program holds it, the last finished frame.
    pub fn frame(&mut self) -> Result<Frame> {
        let mut painter = self.painter.borrow_mut();
        // Before the first frame there is nothing better to show.
        if painter.frame.lines.is_empty() || !self.is_held() {
            painter.capture(&self.terminal)?;
        }
        Ok(painter.frame.clone())
    }

    /// The same frame, read without what is known from the frames before.
    #[cfg(test)]
    pub(crate) fn frame_from_scratch(&self) -> Result<Frame> {
        let known = self.painter.borrow();
        let mut painter = Painter::new(&self.terminal, known.cell)?;
        painter.shift = known.shift;
        painter.capture(&self.terminal)?;
        Ok(painter.frame)
    }

    /// Moves the animated images to the time `now`. Returns when the next one moves.
    pub fn animate(&mut self, now: Duration) -> Result<Option<Duration>> {
        let next = self
            .terminal
            .tick_kitty_animations(now.as_millis() as u64)?;
        Ok(next.map(Duration::from_millis))
    }

    pub(crate) fn situation(&self) -> Result<Situation> {
        Ok(Situation {
            modes: Modes::read(&self.terminal)?,
            columns: self.terminal.cols()?,
            rows: self.terminal.rows()?,
            cell: self.painter.borrow().cell,
        })
    }

    pub fn scroll(&mut self, to: ScrollTo) -> Result<()> {
        let bar = self.terminal.scrollbar()?;
        let mut painter = self.painter.borrow_mut();
        let bottom = (bar.total - bar.len) as f64;
        let here = bar.offset as f64 + painter.shift;
        let target = match to {
            ScrollTo::Lines(lines) => here + lines,
            ScrollTo::Pages(pages) => here + pages * bar.len as f64,
            ScrollTo::Top => 0.0,
            ScrollTo::Bottom => bottom,
            ScrollTo::Row(row) => row,
        };
        if target >= bottom {
            painter.shift = 0.0;
            self.terminal.scroll_viewport(ScrollViewport::Bottom);
        } else {
            let target = target.max(0.0);
            painter.shift = target.fract();
            self.terminal
                .scroll_viewport(ScrollViewport::Row(target as usize));
        }
        Ok(())
    }

    /// Scrolls to the prompt above or below the first row of the view.
    pub fn jump_to_prompt(&mut self, toward: Toward) -> Result<()> {
        // A row that is cut by the edge is neither in view nor above it.
        let top = match toward {
            Toward::Older => self.top().ceil(),
            Toward::Newer => self.top().floor(),
        };
        if let Some(row) = next_prompt(&self.terminal, top as u32, toward)? {
            self.scroll(ScrollTo::Row(row.into()))?;
        }
        Ok(())
    }

    /// How many rows are above the view, with a fraction between two rows.
    pub(crate) fn top(&self) -> f64 {
        let offset = self.terminal.scrollbar().map_or(0, |bar| bar.offset);
        offset as f64 + self.shift()
    }

    /// The same terminal with the same view, that no output will change.
    pub(crate) fn standing_copy(&self) -> Result<Self> {
        let mut copy = Self::from_snapshot(&self.snapshot()?)?;
        copy.stop_hold()?;
        copy.scroll(ScrollTo::Row(self.top()))?;
        Ok(copy)
    }

    /// The user typed: back to the bottom, without selection.
    pub fn typed(&mut self) -> Result<()> {
        self.clear_selection()?;
        self.scroll(ScrollTo::Bottom)
    }

    pub(crate) fn press(&mut self, at: Position, press: Press, now: Duration) -> Result<()> {
        let presses = self
            .selector
            .press(&self.terminal, at, self.shift(), press, now)?;
        if presses == 2 {
            self.select_address(at)?;
        }
        Ok(())
    }

    pub(crate) fn drag(&mut self, at: Position, block: bool) -> Result<()> {
        self.selector.drag(&self.terminal, at, self.shift(), block)
    }

    pub(crate) fn release(&mut self, at: Position) -> Result<()> {
        self.selector.release(&self.terminal, at, self.shift())
    }

    pub(crate) fn wants_selection_scroll(&self) -> bool {
        self.selector.wants_scroll(&self.terminal)
    }

    pub(crate) fn scroll_selection(&mut self) -> Result<()> {
        self.painter.borrow_mut().shift = 0.0;
        self.selector.scroll(&self.terminal)
    }

    pub fn clear_selection(&mut self) -> Result<()> {
        self.selector.clear(&self.terminal)
    }

    /// Selects everything, with the scrollback.
    pub fn select_all(&mut self) -> Result<()> {
        let all = self.terminal.select_all()?;
        self.terminal.set_selection(all.as_ref())?;
        Ok(())
    }

    pub fn selected_text(&self) -> Result<Option<String>> {
        selected_text(&self.terminal)
    }

    /// The text around a position, to look for a link in it.
    pub fn spot(&self, at: Position) -> Result<Option<Spot>> {
        Spot::read(&self.terminal, at, self.shift())
    }

    /// The text of each line on screen, to look for all its links.
    pub fn spots(&self) -> Result<Vec<Spot>> {
        Spot::read_all(&self.terminal)
    }

    /// Two presses on a web address select all of it, not a word of it.
    fn select_address(&mut self, at: Position) -> Result<()> {
        let Some(spans) = self.spot(at)?.and_then(|spot| spot.address_spans()) else {
            return Ok(());
        };
        let (Some(first), Some(last)) = (spans.first(), spans.last()) else {
            return Ok(());
        };
        let top = self.terminal.scrollbar()?.offset as i64;
        let place = |row: i32, column: u16| {
            let y = (top + i64::from(row)) as u32;
            self.terminal
                .grid_ref(Point::Screen(PointCoordinate { x: column, y }))
        };
        let start = place(first.row, first.columns.start)?;
        let end = place(last.row, last.columns.end - 1)?;
        let selection = ghostty_vt::selection::Selection::new(start, end, false);
        self.terminal.set_selection(Some(&selection))?;
        Ok(())
    }

    /// Marks a text in the next frames. For measures.
    pub fn search(&mut self, text: &str) -> Result<()> {
        self.start_search(&text.into(), Start::Quiet)
    }

    /// Marks a text wherever it is. An empty text ends the search.
    pub(crate) fn start_search(&mut self, text: &Arc<str>, start: Start) -> Result<()> {
        let mut painter = self.painter.borrow_mut();
        painter.search.set_text(&self.terminal, text, start)
    }

    /// Goes to the newest match. If the text is the selected one, its match is chosen instead.
    pub(crate) fn search_from_selection(&mut self, text: &Arc<str>) -> Result<()> {
        self.start_search(text, Start::AtNewest)?;
        let selected = self.selected_text()?.unwrap_or_default();
        if !text.is_empty()
            && selected.eq_ignore_ascii_case(text)
            && let Some(selection) = self.terminal.selection()?
        {
            let mut painter = self.painter.borrow_mut();
            painter.search.choose(&self.terminal, &selection)?;
        }
        Ok(())
    }

    /// Goes to the next match, from a place or from the last one. It happens in
    /// [`Screen::search_more`].
    pub(crate) fn go_to_match(&self, from: Option<Place>, toward: Toward) {
        self.painter.borrow_mut().search.go(from, toward);
    }

    pub(crate) fn search_due(&self) -> Option<Instant> {
        self.painter.borrow().search.due()
    }

    /// Searches for about this long, when [`Screen::search_due`] says so.
    pub(crate) fn search_more(&mut self, time: Duration) -> Result<Progress> {
        self.painter.borrow_mut().search.work(&self.terminal, time)
    }

    /// Scrolls if these rows are not all in view, and puts them in the middle.
    pub(crate) fn show_rows(&mut self, first: u32, last: u32) -> Result<()> {
        let rows = f64::from(self.terminal.rows()?);
        let (first, last) = (f64::from(first), f64::from(last));
        let top = self.top();
        if first >= top && last < top + rows {
            return Ok(());
        }
        let above = ((rows - 1.0) / 2.0).floor();
        self.scroll(ScrollTo::Row((first - above).max(0.0)))
    }

    pub(crate) fn shift(&self) -> f64 {
        self.painter.borrow().shift
    }
}
