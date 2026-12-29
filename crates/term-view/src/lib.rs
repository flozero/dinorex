//! Draws a terminal of `dinorex-term` in a GPUI window, and sends it what the user does.
//!
//! # To put one in the app
//!
//! 1. Call [`init`] once at start, after `dinorex_ui::init`. It adds the icon
//!    font.
//! 2. Call [`TerminalView::open`] once for each terminal block, and keep the view while the block
//!    exists, also in hidden tabs. Open another one if the block moves to another session.
//! 3. Use it as a child: it fills its parent. The app paints the pane, its corners and its default
//!    background. The view paints a background only when a program changed it.
//! 4. Subscribe to [`TerminalEvent`], and give the events of the block to
//!    [`TerminalView::block_event`]: copies from programs and bells come that way.
//!
//! ```ignore
//! let view = TerminalView::open(&rex, &session, &block, window, cx)?;
//! cx.subscribe(&view, |this, view, event: &TerminalEvent, cx| ...);
//! view.update(cx, |view, cx| view.focus(window, cx));
//! ```
//!
//! # What to call
//!
//! - [`TerminalView::focus`] for the pane that gets the keyboard. The view takes the block for this
//!   window (size and colors) when it has the focus, and when the user types or points at it.
//! - [`TerminalView::set_visible`] when its tab hides or comes back. A hidden view costs nothing
//!   and keeps its size.
//! - [`TerminalView::set_inactive`] for the look of the panes without the focus. Do not fade the view
//!   from the outside too: transparent colors show the seams of Powerline prompts.
//! - [`TerminalView::set_moving`] while the pane moves, and [`TerminalView::set_block`] when a
//!   pending block gets its id.
//! - [`TerminalView::scroll_lines`] and [`TerminalView::scroll_pages`] for actions with a number.
//! - [`TerminalView::set_padding`] when the header of the pane is hidden: the view then needs some
//!   space above the text.
//!
//! # Animations of panes
//!
//! The size of the view is the size of the terminal: programs redraw when it changes. Give it its
//! last size from the first frame, in a parent that clips and moves. The text then stays still. The
//! view can be cached: it asks for a new drawing when it needs one.
//!
//! # Keys
//!
//! Every key that reaches the view goes to the program. The app takes its shortcuts before, and
//! runs the actions of `actions.rs` on the view. While a key may be the start of a longer shortcut,
//! [`TerminalView::keep_keys`] makes the view keep it, and [`TerminalView::release_keys`] sends it
//! or forgets it.

mod actions;
mod blink;
mod cell;
mod clipboard;
mod clipboard_read;
mod drawing;
mod font_size;
mod grid;
mod images;
mod input;
mod keys;
mod leader;
mod links;
mod mouse;
mod opening;
mod paint;
mod paste;
mod prompt;
mod row;
mod runnable;
mod scroll;
mod shape;
mod sprite;
#[cfg(test)]
mod tests;
mod view;

pub use actions::*;
pub use dinorex_term::Target;
pub use grid::Padding;
pub use input::server_key;
pub use keys::place_name;
pub use view::{TerminalEvent, TerminalView};

use std::borrow::Cow;

use gpui::App;

/// Adds the icon font of terminals.
pub fn init(cx: &mut App) {
    let added = cx
        .text_system()
        .add_fonts(vec![Cow::Borrowed(shape::ICONS)]);
    if let Err(error) = added {
        log::warn!("the icon font was not added: {error}");
    }
    font_size::init(cx);
}
