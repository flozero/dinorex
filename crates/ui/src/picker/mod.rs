//! A list with a search field: the command palette, the session switcher, a question of a
//! script. It knows nothing about what the items mean.
//!
//! The caller describes pages with plain data, and gets a [`PickerEvent`] for all that happens:
//!
//! ```ignore
//! let items = vec![
//!     Item::new("tab.new", "New Tab").shortcut("Ctrl+Shift+T"),
//!     Item::new("theme", "Change Theme…").keywords("colors").opens_page(),
//!     Item::new("pane.close", "Close Pane").disabled("There is no pane."),
//! ];
//! let page = Page::new("commands", "Search commands…", vec![Section::new(items)]);
//! let picker = cx.new(|cx| Picker::new(Kind::Palette, page, window, cx));
//!
//! cx.subscribe_in(&picker, window, |this, picker, event, window, cx| match event {
//!     PickerEvent::Chosen { item, .. } if item == "theme" => {
//!         let mut page = Page::new("theme", "Change theme…", this.themes()).titled("Theme");
//!         page.previews = true;
//!         page.starts_on_checked = true;
//!         picker.update(cx, |picker, cx| picker.open(page, window, cx));
//!     }
//!     PickerEvent::Previewed { item, .. } => this.show_theme(item),
//!     PickerEvent::Cancelled { page } if page == "theme" => this.restore_theme(),
//!     PickerEvent::Chosen { item, .. } => {
//!         this.picker = None;
//!         this.run(item);
//!     }
//!     PickerEvent::Dismissed { .. } => this.picker = None,
//!     _ => {}
//! })
//! .detach();
//! ```
//!
//! What the caller must do:
//!
//! - Draw the picker above the rest, with `deferred`, in an element as large as the window.
//!   Nothing may cover the window behind it: a click outside closes the picker and reaches what
//!   is under the pointer. A [`Kind::Popup`] is placed by the caller.
//! - Drop the picker after `Chosen`, `Confirmed`, `Entered` or `Dismissed`, or open another page.
//!   Nothing is cancelled when it is dropped.
//! - Give the focus back, except after a click outside, that has already moved it.
//! - Fade a popup in and out with `Motion::PopupIn` and `PopupOut`. The palette has no animation.
//!
//! Items that come later go in with [`Picker::set_sections`], and `Page::loading` says that some
//! are still missing. When the caller searches by itself, for example on another computer, it
//! sets `Page::searched` and answers to `Typed`.

mod control;
pub mod keys;
mod list;
mod page;
mod row;
mod search;
mod sizes;
mod state;
mod view;

pub use control::{Picker, PickerEvent};
pub use list::Move;
pub use page::{Action, Heading, Item, ItemIcon, Mode, Page, Section};
pub use sizes::{Kind, Sizes};
