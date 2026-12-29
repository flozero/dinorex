//! The look of dinorex: theme, settings, motion, icons and the small shared pieces.

mod assets;
mod callout;
mod fading_edges;
mod fading_text;
mod icon;
mod icon_button;
mod keycap;
mod marquee;
mod metrics;
mod motion;
mod notice;
mod notice_area;
mod notice_queue;
pub mod picker;
mod pill_button;
mod popup;
mod program_tile;
mod scaled;
mod settings;
mod terminal_colors;
mod text_field;
mod theme;
mod ticks;
mod tooltip;
mod typography;
mod working;

pub use assets::Assets;
pub use callout::{Callout, Target, callout};
pub use fading_edges::{FadingEdges, fading_edges};
pub use fading_text::{FadingText, fading_text};
pub use icon::{Glyph, Icon};
pub use icon_button::{IconButton, icon_button};
pub use keycap::keycap;
pub use marquee::{Marquee, marquee};
pub use metrics::Metrics;
pub use motion::Motion;
pub use notice::{Notice, NoticeKind};
pub use notice_area::NoticeArea;
pub use pill_button::{PillKind, pill_button};
pub use popup::{Elevation, hairline, popup};
pub use program_tile::{Tile, deck_width, tile_deck};
pub use scaled::{Scaled, scaled};
pub use settings::*;
pub use terminal_colors::TerminalColors;
pub use text_field::{text_field, text_field_colored};
pub use theme::{Palette, Surfaces, Theme};
pub use tooltip::Tooltip;
pub use typography::{ICON_FONT, TextRole, Typography, UI_FONT, text_width, ui_font_size};
pub use working::{Working, working};

use gpui::{App, Window};
use std::time::Duration;

/// A question can come while the user types: Enter only answers after this long without a key.
pub const CALM: Duration = Duration::from_millis(500);

/// Loads the fonts and sets the theme and the settings. Call it once at start.
pub fn init(settings: Settings, cx: &mut App) {
    gpui_base::init(cx);
    cx.text_system()
        .add_fonts(assets::fonts())
        .expect("the bundled fonts are valid");
    let theme = Theme::new(&settings, cx.window_appearance());
    cx.set_global(theme);
    cx.set_global(settings);
}

/// Changes the settings and redraws every window with them.
pub fn update_settings(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    change(cx.global_mut::<Settings>());
    refresh_theme(cx);
}

/// Follows the system between light and dark for as long as the window lives.
pub fn follow_system_appearance(window: &mut Window) {
    window
        .observe_window_appearance(|_, cx| refresh_theme(cx))
        .detach();
}

fn refresh_theme(cx: &mut App) {
    let theme = Theme::new(Settings::get(cx), cx.window_appearance());
    cx.set_global(theme);
    cx.refresh_windows();
}
