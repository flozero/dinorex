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
//! # To find, to jump and to copy
//!
//! No key is bound to these methods: the app has them as actions.
//!
//! - [`TerminalView::find`] opens the find bar, with the selection or the last search. Then
//!   [`TerminalView::find_next`] goes up and [`TerminalView::find_previous`] goes down. Also
//!   [`TerminalView::use_selection_for_find`], [`TerminalView::close_find`] and
//!   [`TerminalView::is_finding`].
//! - The field of the bar has a focus of its own. Ask [`TerminalView::has_focus`] to know if the
//!   user types in this pane, and call [`TerminalView::focus`] when another pane gets the keyboard.
//! - [`TerminalView::previous_prompt`] and [`TerminalView::next_prompt`], for shells that mark
//!   their prompts (OSC 133).
//! - [`TerminalView::enter_copy_mode`], [`TerminalView::leave_copy_mode`] and
//!   [`TerminalView::is_copying`]. [`TerminalView::copy_mode_action`] does what a key does there.
//!   [`COPY_MODE_KEYS`] has the default keys, one line for each. The app has them as shortcuts of
//!   the mode `copy`, so that the user can change them: it calls [`TerminalView::leave_copy_keys`],
//!   and answers [`TerminalEvent::CopyModeCharacter`] for what an input method writes. Without that
//!   call the view uses the table itself.
//!
//! # Animations of panes
//!
//! The size of the view is the size of the terminal: programs redraw when it changes. Give it its
//! last size from the first frame, in a parent that clips and moves. The text then stays still. The
//! view can be cached: it asks for a new drawing when it needs one.
//!
//! # Keys
//!
//! Every key pressed in the view goes to the program, not one that was already down when the view
//! got the keyboard. The app takes its shortcuts before, and
//! runs the actions of `actions.rs` on the view. While a key may be the start of a longer shortcut,
//! [`TerminalView::keep_keys`] makes the view keep it, and [`TerminalView::release_keys`] sends it
//! or forgets it.

mod actions;
mod blink;
mod cell;
mod clipboard;
mod clipboard_read;
mod copy_keys;
mod copy_mode;
mod cursor_glide;
mod cursor_trail;
mod drag_out;
mod drawing;
mod faces;
mod files;
mod find_bar;
mod font_size;
mod fonts;
mod grid;
mod images;
mod ink;
mod input;
mod keys;
mod leader;
mod links;
mod mouse;
mod opening;
mod paint;
mod paste;
mod plain_text;
mod program_color;
mod prompt;
mod row;
mod runnable;
mod sample;
mod scroll;
mod selection;
mod shape;
mod sprite;
mod styles;
#[cfg(test)]
mod tests;
mod typed_path;
mod view;

pub use actions::*;
pub use clipboard::Sending;
pub use copy_keys::{COPY_MODE_KEYS, CopyModeAction};
pub use dinorex_term::{Motion, Selecting, Target, Toward};
pub use find_bar::FindShortcuts;
pub use fonts::missing_styles;
pub use grid::Padding;
pub use input::server_key;
pub use keys::place_name;
pub use runnable::could_run;
pub use sample::sample;
pub use styles::styles;
pub use typed_path::shell_word;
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
