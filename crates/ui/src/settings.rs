//! Every setting the interface reads, with the default values of the Mac app.

use gpui::{App, Global, Pixels, SharedString, px};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorScheme {
    /// Follows the system.
    #[default]
    Auto,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Density {
    #[default]
    Comfortable,
    Compact,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AnimationStyle {
    #[default]
    Snappy,
    /// A spring that goes a little too far and comes back.
    Natural,
    Off,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolbarPlacement {
    #[default]
    Above,
    Below,
    Left,
    Right,
}

/// When a bar that can hide is on screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Visibility {
    #[default]
    Always,
    OnHover,
    Hidden,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HighlightAnimation {
    #[default]
    Fade,
    Move,
    Off,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConfirmClose {
    Never,
    /// Asks while a program is working, waiting or just finished.
    #[default]
    Automatic,
    Always,
}

/// Values marked "guess" have no public default: check them against the Mac app.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub color_scheme: ColorScheme,
    /// Colors the window with the theme instead of neutral greys.
    pub tint_with_theme: bool,
    pub density: Density,
    pub animation: AnimationStyle,

    pub toolbar_placement: ToolbarPlacement,
    pub toolbar_visibility: Visibility,
    /// Tabs share the whole bar instead of stopping at their largest width.
    pub tabs_fill_space: bool,
    /// Pane icons shown by one tab, 0 to 5.
    pub tab_icon_count: usize,
    pub scroll_blocked_message: bool, // guess
    pub sidebar_width: Pixels,
    pub sidebar_text_size: Pixels,

    pub pane_header: Visibility,
    pub pane_highlight: bool,                         // guess
    pub pane_highlight_opacity: f32,                  // guess
    pub pane_highlight_animation: HighlightAnimation, // guess
    pub inactive_content_opacity: f32,
    pub inactive_surface_opacity: f32,
    /// Shares the space evenly when a pane opens or closes.
    pub autobalance_splits: bool,
    pub focus_follows_mouse: bool,
    pub confirm_close: ConfirmClose,
    pub undo_close_limit: Duration, // guess

    pub terminal_font: SharedString,
    pub terminal_font_size: Pixels,
    pub terminal_padding_x: Pixels,
    pub terminal_padding_y: Pixels,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            color_scheme: ColorScheme::default(),
            tint_with_theme: false,
            density: Density::default(),
            animation: AnimationStyle::default(),

            toolbar_placement: ToolbarPlacement::default(),
            toolbar_visibility: Visibility::default(),
            tabs_fill_space: false,
            tab_icon_count: 5,
            scroll_blocked_message: true,
            sidebar_width: px(240.),
            sidebar_text_size: px(13.),

            pane_header: Visibility::default(),
            pane_highlight: false,
            pane_highlight_opacity: 1.,
            pane_highlight_animation: HighlightAnimation::default(),
            inactive_content_opacity: 0.7,
            inactive_surface_opacity: 0.7,
            autobalance_splits: true,
            focus_follows_mouse: false,
            confirm_close: ConfirmClose::default(),
            undo_close_limit: Duration::from_secs(60),

            terminal_font: "JetBrains Mono".into(),
            terminal_font_size: px(13.),
            terminal_padding_x: px(10.),
            terminal_padding_y: px(6.),
        }
    }
}

impl Global for Settings {}

impl ToolbarPlacement {
    /// Whether the tabs are in a sidebar.
    pub fn is_sidebar(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

impl Settings {
    pub fn get(cx: &App) -> &Self {
        cx.global::<Self>()
    }
}
