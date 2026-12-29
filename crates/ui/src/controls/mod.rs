//! The controls of the settings: cards with rows, switches, menus, fields, sheets.
//!
//! `cargo run -p dinorex-ui --example controls` shows them all.
//!
//! - Most of them are plain elements: give the value, and take the new one in `on_change`. They
//!   keep nothing, so what they show is always what the settings say.
//! - What the user types in needs a view that lives as long as the page: [`NumberField`],
//!   [`ColorField`], and an `InputState` for [`text_box`] and [`search_box`].
//!
//! ```ignore
//! card()
//!     .child(setting_row("Ligatures").about("Draws -> as one symbol.").control(
//!         switch("ligatures", settings.terminal_ligatures)
//!             .on_change(|on, _, cx| update_settings(cx, |s| s.terminal_ligatures = on)),
//!     ))
//!     .child(setting_row("Pane style").control(
//!         segmented("density", labels, selected).on_change(|index, _, cx| ...),
//!     ))
//! ```
//!
//! # Keyboard
//!
//! Tab goes from one control to the next, if the first view of the window is `gpui_base::Root`.
//! Space and Enter press, the arrows change a value or move in a list, Escape closes. A control
//! shows a ring only when the keyboard brought the focus there.

mod button;
mod card;
mod color_field;
mod menu_button;
mod nav_row;
mod number_field;
mod segmented;
mod sheet;
mod slider;
mod switch;
#[cfg(test)]
mod tests;
mod text_box;

pub use button::{Button, button};
pub use card::{Card, SettingRow, card, card_section, setting_row};
pub use color_field::{ColorField, ColorPicked};
pub use menu_button::{MenuButton, menu_button};
pub use nav_row::{NavRow, nav_row};
pub use number_field::{NumberChanged, NumberField};
pub use segmented::{Segmented, segmented};
pub use sheet::{Sheet, sheet};
pub use slider::{Slider, slider};
pub use switch::{Switch, switch};
pub use text_box::{search_box, text_box};

use crate::Theme;
use gpui::{App, BoxShadow, Window, px};
use std::rc::Rc;

/// What a control calls with its new value.
type OnChange<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

/// Around the control that has the focus.
fn focus_ring(cx: &App) -> Vec<BoxShadow> {
    let accent = Theme::get(cx).palette.accent.opacity(0.55);
    vec![BoxShadow::new(px(0.), px(0.), accent).spread_radius(px(3.))]
}

/// How much is left of a control that cannot be used.
const DISABLED: f32 = 0.4;
