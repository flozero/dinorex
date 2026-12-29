//! The look of dinorex: theme, settings, motion, icons and the small shared pieces.

mod assets;
mod callout;
pub mod color;
pub mod controls;
mod fading_edges;
mod fading_text;
mod fonts;
mod hop;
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
mod qr;
mod scaled;
mod scroll_bar;
pub mod settings;
mod terminal_colors;
mod text_field;
mod theme;
pub mod themes;
mod ticks;
mod tooltip;
mod typography;
mod working;

pub use assets::Assets;
pub use callout::{Callout, Target, callout};
pub use fading_edges::{FadingEdges, fading_edges};
pub use fading_text::{FadingText, fading_text};
pub use fonts::{Fonts, load_fonts, watch_fonts};
pub use hop::hop;
pub use icon::{Glyph, Icon};
pub use icon_button::{IconButton, attention_dot, icon_button};
pub use keycap::keycap;
pub use marquee::{Marquee, marquee};
pub use metrics::Metrics;
pub use motion::Motion;
pub use notice::{Notice, NoticeKind};
pub use notice_area::NoticeArea;
pub use pill_button::{PillKind, pill_button};
pub use popup::{Elevation, hairline, popup};
pub use program_tile::{Tile, deck_width, tile_deck};
pub use qr::QrCode;
pub use scaled::{Scaled, scaled};
pub use scroll_bar::{ShowBar, scroll_bar};
pub use settings::*;
pub use terminal_colors::TerminalColors;
pub use text_field::{text_field, text_field_colored};
pub use theme::{Palette, Surfaces, Theme};
pub use themes::{Themes, preview_theme, try_theme};
pub use tooltip::Tooltip;
pub use typography::{ICON_FONT, TextRole, Typography, UI_FONT, text_width, ui_font_size};
pub use working::{Working, working};

use gpui::{App, Window, WindowBackgroundAppearance};
use std::time::Duration;

/// A question can come while the user types: Enter only answers after this long without a key.
pub const CALM: Duration = Duration::from_millis(500);

/// Loads the fonts and sets the theme and the settings. Call it once at start.
pub fn init(settings: Settings, cx: &mut App) {
    gpui_base::init(cx);
    cx.text_system()
        .add_fonts(assets::fonts())
        .expect("the bundled fonts are valid");
    let themes = Themes::default();
    let theme = Theme::new(&settings, cx.window_appearance(), &themes);
    cx.set_global(theme);
    cx.set_global(themes);
    cx.set_global(settings);
    cx.set_global(settings::store::Store::default());
    scroll_bar::init(cx);
}

/// Reads the files of the user, then follows them: settings, themes, and the theme of Omarchy.
/// Call it after [`init`].
pub fn follow_user_files(cx: &mut App) {
    if let Some(folder) = settings::files::config_folder() {
        themes::follow_themes_folder(folder.join("themes"), cx);
        follow_settings_file(folder.join("settings.json"), cx);
    }
    if let Some(folder) = themes::omarchy_folder() {
        themes::follow_omarchy_theme(folder, cx);
    }
}

/// Follows the system between light and dark for as long as the window lives.
pub fn follow_system_appearance(window: &mut Window, cx: &App) {
    show_behind(window, cx);
    window
        .observe_window_appearance(|_, cx| refresh_theme(cx))
        .detach();
}

/// Asks the compositor to blur what a window lets through.
fn show_behind(window: &mut Window, cx: &App) {
    let is_solid = Settings::get(cx).window_transparency == 0.;
    window.set_background_appearance(match is_solid {
        true => WindowBackgroundAppearance::Transparent,
        false => WindowBackgroundAppearance::Blurred,
    });
}

/// The same for the windows that are already open.
fn show_behind_all(cx: &mut App) {
    // Later: the window that changes the setting cannot be used now.
    cx.defer(|cx| {
        for window in cx.windows() {
            // It fails for a window that has just closed.
            let _ = window.update(cx, |_, window, cx| show_behind(window, cx));
        }
    });
}

/// Works out the theme again, and redraws every window.
fn refresh_theme(cx: &mut App) {
    let theme = Theme::new(Settings::get(cx), cx.window_appearance(), Themes::get(cx));
    // Views do more when the theme changes than when they are drawn.
    if theme != *Theme::get(cx) {
        cx.set_global(theme);
    }
    cx.refresh_windows();
}
