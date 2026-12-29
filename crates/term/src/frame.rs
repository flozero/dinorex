//! What the drawing side gets: a picture of the terminal that never changes.

use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

pub use ghostty_vt::render::{CursorVisualStyle as CursorShape, RowId};

use crate::image::Image;
use crate::row::Row;
use crate::{Rgb, modes::Modes};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    pub status: Status,
    pub columns: u16,
    pub rows: u16,
    /// From top to bottom. One more than `rows` while the view is between two rows: then draw
    /// everything [`Scroll::shift`] rows higher, and clip.
    pub lines: Vec<Line>,
    /// `None` when it is hidden, out of view, or when the program has ended.
    pub cursor: Option<Cursor>,
    pub colors: Colors,
    pub images: Arc<[Image]>,
    pub scroll: Scroll,
    pub has_selection: bool,
    pub modes: Modes,
    /// The title the program set. Empty if none.
    pub title: Arc<str>,
    /// The folder of the shell, if it is on this machine and the shell says it.
    pub folder: Option<Arc<Path>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Status {
    /// Nothing came yet: there is no line to draw.
    #[default]
    Opening,
    Live,
    /// The connection was lost. The screen is the last one.
    Reconnecting,
    /// The program ended. The screen stays.
    Exited(i64),
    /// Nothing more will come. The text says why, if it is an error.
    Ended(Option<String>),
}

#[derive(Clone, Debug)]
pub struct Line {
    /// Stays with the line when it scrolls. For animations: to keep shaped text, use the row's key.
    pub id: RowId,
    pub row: Arc<Row>,
    pub selected: Option<Range<u16>>,
}

impl PartialEq for Line {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.row.key == other.row.key && self.selected == other.selected
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub column: u16,
    /// Counted from the first line of the frame.
    pub row: u16,
    /// It stands on a character that takes two columns.
    pub wide: bool,
    pub shape: CursorShape,
    /// The program asks for a cursor that blinks.
    pub blinking: bool,
}

/// The colors now. A program can change them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Colors {
    pub foreground: Rgb,
    pub background: Rgb,
    /// `None`: the color of the text.
    pub cursor: Option<Rgb>,
}

/// Where the view is, in rows. For a scrollbar.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Scroll {
    /// Everything there is, with the scrollback.
    pub total: u64,
    /// How many are above the view. With a fraction when the view is between two rows.
    pub top: f64,
    /// How many are in the view.
    pub visible: u64,
}

impl Scroll {
    pub fn at_bottom(&self) -> bool {
        self.top + self.visible as f64 >= self.total as f64
    }

    /// The part of the first line that is above the view, from 0 to 1.
    pub fn shift(&self) -> f32 {
        self.top.fract() as f32
    }
}
