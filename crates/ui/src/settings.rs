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

/// Where notices show in the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoticePosition {
    TopLeft,
    TopCenter,
    TopRight,
    BottomLeft,
    BottomCenter,
    #[default]
    BottomRight,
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
    /// Tabs share the whole bar instead of stopping at their largest width.
    pub tabs_fill_space: bool,
    /// Pane icons shown by one tab, 0 to 5.
    pub tab_icon_count: usize,
    pub scroll_blocked_message: bool, // guess
    pub sidebar_width: Pixels,
    pub sidebar_text_size: Pixels,

    pub pane_highlight: bool,                         // guess
    pub pane_highlight_opacity: f32,                  // guess
    pub pane_highlight_animation: HighlightAnimation, // guess
    pub inactive_content_opacity: f32,
    pub inactive_surface_opacity: f32,
    /// Shares the space evenly when a pane opens or closes.
    pub autobalance_splits: bool,
    pub focus_follows_mouse: bool,
    pub confirm_close: ConfirmClose,
    /// How long a program has "just finished", for the question before closing.
    pub just_finished_limit: Duration, // guess
    pub undo_close_limit: Duration, // guess
    /// Closes a session with its last tab, instead of keeping it empty.
    pub close_empty_sessions: bool, // guess

    /// Lets `rex do` and scripts run the actions of the app.
    pub allow_remote_control: bool, // guess

    pub notice_position: NoticePosition,
    /// How long a notice stays. Errors stay until they are closed.
    pub notice_duration: Duration, // guess
    pub warning_duration: Duration, // guess
    /// A shorter loss of the connection does not show.
    pub connection_grace: Duration, // guess

    /// Ctrl+J and Ctrl+K move in the lists that have a search field.
    pub vim_motions_in_lists: bool, // guess
    /// After the first key of a sequence, shows what can come next.
    pub sequence_hints: bool, // guess
    pub sequence_hint_delay: Duration, // guess
    /// Shows the mode that is on, and its keys.
    pub mode_hint: bool,
    /// Shows the shortcut of each tab while its modifiers are held.
    pub tab_shortcut_hints: bool, // guess
    pub tab_shortcut_delay: Duration,
    /// Insert Path offers the paths inserted last.
    pub recent_paths: bool, // guess

    pub terminal_font: SharedString,
    pub terminal_font_size: Pixels,
    pub terminal_padding_x: Pixels,
    pub terminal_padding_y: Pixels,
    /// A terminal that opens faster shows nothing meanwhile.
    pub terminal_opening_grace: Duration, // guess
    /// After this long without output, a terminal has failed to open.
    pub terminal_opening_limit: Duration, // guess
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            color_scheme: ColorScheme::default(),
            tint_with_theme: false,
            density: Density::default(),
            animation: AnimationStyle::default(),

            toolbar_placement: ToolbarPlacement::default(),
            tabs_fill_space: false,
            tab_icon_count: 5,
            scroll_blocked_message: true,
            sidebar_width: px(240.),
            sidebar_text_size: px(13.),

            pane_highlight: false,
            pane_highlight_opacity: 1.,
            pane_highlight_animation: HighlightAnimation::default(),
            inactive_content_opacity: 0.7,
            inactive_surface_opacity: 0.7,
            autobalance_splits: true,
            focus_follows_mouse: false,
            confirm_close: ConfirmClose::default(),
            just_finished_limit: Duration::from_secs(60),
            undo_close_limit: Duration::from_secs(60),
            close_empty_sessions: true,

            allow_remote_control: true,

            notice_position: NoticePosition::default(),
            notice_duration: Duration::from_secs(5),
            warning_duration: Duration::from_secs(10),
            connection_grace: Duration::from_millis(700),

            vim_motions_in_lists: true,
            sequence_hints: true,
            sequence_hint_delay: Duration::from_millis(500),
            mode_hint: true,
            tab_shortcut_hints: true,
            tab_shortcut_delay: Duration::from_millis(500),
            recent_paths: true,

            terminal_font: "JetBrains Mono".into(),
            terminal_font_size: px(13.),
            terminal_padding_x: px(10.),
            terminal_padding_y: px(0.),
            terminal_opening_grace: Duration::from_millis(400),
            terminal_opening_limit: Duration::from_secs(10),
        }
    }
}

impl Global for Settings {}

impl NoticePosition {
    /// The corner or edge, from (0, 0) at the top left to (1, 1) at the bottom right.
    pub fn anchor(self) -> (f32, f32) {
        match self {
            Self::TopLeft => (0., 0.),
            Self::TopCenter => (0.5, 0.),
            Self::TopRight => (1., 0.),
            Self::BottomLeft => (0., 1.),
            Self::BottomCenter => (0.5, 1.),
            Self::BottomRight => (1., 1.),
        }
    }
}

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
