//! The terminals of dinorex, without their drawing.
//!
//! [`Terminal::open`] starts one thread for a terminal block. The thread applies what the server
//! sends to Ghostty's own state (`libghostty-vt`) and publishes pictures of it, the [`Frame`]s.
//!
//! # To draw
//!
//! - Keep one [`Terminal`] for each block that is open. Wait for frames in a task, and ask the
//!   window for a new drawing each time:
//!   `while frames.changed().await { view.update(cx, |_, cx| cx.notify()) }`.
//! - Call [`Terminal::frame`] when you draw, once, and nowhere else. The terminal stops making
//!   frames after a few that nobody took, so a covered window costs nothing.
//!   Call [`Terminal::set_visible`] when the terminal goes to a hidden tab and back.
//! - Draw [`Frame::lines`] from the top, moved up by [`Scroll::shift`] of a row. There is one more
//!   line than [`Frame::rows`] when the view is between two rows.
//! - Keep the shaped text of a row under [`Row::key`]: two rows with the same key look the same,
//!   and a row that did not change is the same `Arc`. [`Line::id`] follows a line when it scrolls.
//! - The background of the default color is not in the runs. Draw [`Colors::background`] once,
//!   then [`Run`]s that have a background, [`Image`]s, text, selection and cursor. The layer of an
//!   image says between which of them it goes.
//! - The shape of the cursor is the one of a pane with the focus. The drawing makes it hollow
//!   without the focus, and makes it and the text blink.
//!
//! # Input
//!
//! - Keys, text and pastes go to [`Terminal::input`]. The server encodes them.
//! - The mouse goes to `mouse_down`, `mouse_move`, `mouse_up` and `wheel`, with a [`Position`] in
//!   cells. They choose between the program, the selection and the scrollback.
//! - [`Terminal::selected_text`] and [`Terminal::spot`] answer later: wait for them in a task.
//!   Then call [`Spot::link`] on a background thread, since it looks for files.
//!
//! # Limits
//!
//! - ghostty-vt keeps at most 10 MB of images when it reads a snapshot, and has no option for it.
//!   Older images above that are gone when a terminal is opened again.
//! - Programs cannot ask for shift with the mouse: ghostty-vt does not say if they did. Shift
//!   always selects.

mod clipboard;
mod engine;
mod folder;
mod frame;
mod image;
mod link;
mod modes;
mod painter;
mod router;
mod row;
mod screen;
mod selection;
mod terminal;
#[cfg(test)]
mod tests;
mod theme;

pub use clipboard::{ClipboardQueries, ClipboardQuery};
pub use engine::Source;
pub use frame::{Colors, Cursor, CursorShape, Frame, Line, RowId, Scroll, Status};
pub use image::{Image, ImageBounds, ImageLayer, Pixels, SourceRect};
pub use link::{Link, Span, Spot, Target};
pub use modes::{Modes, MouseReports};
pub use row::{Cell, Row, Run, Style};
pub use screen::{CursorDefaults, Screen, ScrollTo};
pub use selection::Position;
pub use terminal::{Frames, Terminal};

pub use ghostty_vt::style::{RgbColor as Rgb, Underline};

pub type Result<T> = std::result::Result<T, ghostty_vt::Error>;
