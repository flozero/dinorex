//! The settings: what they are, their file and how they change.
//!
//! - [`Settings`] has a field for each setting that works. Views read it with [`Settings::get`].
//! - [`list`] describes every setting: name, text, place in the pages, kind of control, default.
//!   The settings window, the search and the scripts read that list.
//! - [`store`] keeps the file `~/.config/dinorex/settings.json` and the settings in step.
//!
//! # To add a setting
//!
//! 1. Add a field here, with its default value.
//! 2. Add a line in the page it belongs to, in `list/`. A setting without a field is
//!    [`Field::Later`]: it is known, but no page shows it.
//!
//! # To change one
//!
//! ```ignore
//! update_settings(cx, |settings| settings.density = Density::Compact);
//! change_setting("interface.panes.density", json!("compact"), cx)?;
//! reset_setting("interface.panes.density", cx);
//! ```
//!
//! Every window follows at once, and the file is written a moment later. For a choice that the
//! user tries before taking it, see [`preview_settings`].

mod choices;
pub mod files;
pub mod list;
pub mod store;
mod value;

pub use choices::*;
pub use list::{Checked, Control, Field, Page, Section, Setting};
pub use store::{
    Store, can_reset, cancel_preview, change_setting, follow_settings_file, force_settings,
    is_setting_unsure, keep_preview, preview_settings, reset_setting, reset_settings,
    settings_file, settings_problem, update_settings,
};
pub use value::{Choice, Stored, number};

use gpui::{App, Global, Pixels, SharedString, px};
use std::time::Duration;

/// What happens when a program gets a status.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StatusAlerts {
    /// On the tabs and in Activity. Without it, nothing else happens either.
    pub shown: bool,
    pub notifies: bool,
    pub sound: Sound,
}

impl StatusAlerts {
    const fn with(sound: Sound) -> Self {
        Self {
            shown: true,
            notifies: true,
            sound,
        }
    }
}

/// The panel that a shortcut of the desktop shows over everything.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuickTerminal {
    pub edge: QuickEdge,
    pub screen: QuickScreen,
    /// Shares of the screen.
    pub width: f32,
    pub height: f32,
    pub close_unfocused: bool,
    /// The tabs, when there are several.
    pub toolbar: ShownWhen,
}

impl Default for QuickTerminal {
    fn default() -> Self {
        Self {
            edge: QuickEdge::default(),
            screen: QuickScreen::default(),
            width: 0.6,
            height: 0.5,
            close_unfocused: true,
            toolbar: ShownWhen::Always,
        }
    }
}

/// Where each default comes from is in the [`list`]. The fields that are not there are values of
/// the interface that the user does not choose.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub color_scheme: ColorScheme,
    pub interface_style: InterfaceStyle,
    /// Colors the window with the theme instead of neutral greys.
    pub tint_with_theme: bool,
    /// From 0 to 1. The compositor may blur what is behind.
    pub window_transparency: f32,
    pub density: Density,
    pub animation: AnimationStyle,
    pub most_frames: MostFrames,

    /// The names of themes. See [`crate::themes`].
    pub light_theme: SharedString,
    pub dark_theme: SharedString,
    /// The colors 16 to 255 come from the theme instead of the usual ones.
    pub light_extended_palette: bool,
    pub dark_extended_palette: bool,
    /// The current theme of Omarchy takes the place of the two others.
    pub follow_omarchy: bool,

    pub toolbar_placement: ToolbarPlacement,
    /// The bar, or the first line of the sidebar.
    pub toolbar_shown: ShownWhen,
    /// Names of [`BarButton`], with commas.
    pub hidden_bar_buttons: SharedString,
    /// Names of [`PaneButton`], with commas.
    pub hidden_pane_buttons: SharedString,
    /// Buttons for the panes that had the focus before.
    pub back_forward_buttons: bool,
    /// Tabs share the whole bar instead of stopping at their largest width.
    pub tabs_fill_space: bool,
    /// Pane icons shown by one tab, 0 to 5.
    pub tab_icon_count: usize,
    pub tab_icon_colors: IconColors,
    pub shell_icon: ShellIcon,
    pub scroll_blocked_message: bool,
    pub sidebar_width: Pixels,
    pub sidebar_text_size: Pixels,
    pub sidebar_swipe: SidebarSwipe,

    pub pane_headers: ShownWhen,
    pub pane_highlight: bool,
    pub pane_highlight_color: HighlightColor,
    pub pane_highlight_opacity: f32,
    pub pane_highlight_animation: HighlightAnimation,
    pub inactive_content_opacity: f32,
    pub inactive_surface_opacity: f32,
    /// Shares the space evenly when a pane opens or closes.
    pub autobalance_splits: bool,
    pub minimized_corner: MinimizedCorner,
    pub quick_terminal: QuickTerminal,
    /// The name of a remote host. Empty: this computer.
    pub quick_terminal_host: SharedString,
    pub focus_follows_mouse: bool,
    pub confirm_close: ConfirmClose,
    /// How long a program has "just finished", for the question before closing.
    pub just_finished_limit: Duration,
    pub undo_close_limit: Duration,
    /// Closes a session with its last tab, instead of keeping it empty.
    pub close_empty_sessions: bool,
    /// Starts a server that nobody uses again, when a newer one is installed.
    pub restarts_idle_server: bool,

    /// The desktop starts dinorex.
    pub open_at_login: bool,
    /// It then shows a window, instead of waiting for the Quick Terminal or another launch.
    pub window_at_login: bool,
    /// Lets `rex do` and scripts run the actions of the app.
    pub allow_remote_control: bool,

    pub notice_position: NoticePosition,
    /// How long a notice stays. Errors stay until they are closed.
    pub notice_duration: Duration,
    pub warning_duration: Duration,
    /// The dots of the tabs, and Activity.
    pub tab_activity: bool,
    /// Activity also has the programs that say that they do nothing.
    pub idle_in_activity: bool,
    pub activity_grouping: ActivityGrouping,
    /// The desktop shows the statuses, while another app is in front.
    pub system_notifications: bool,
    /// Programs can ask for a notification.
    pub program_notifications: bool,
    pub tells_tailscale_sign_in: bool,
    pub tells_tailscale_approval: bool,
    pub tells_tailscale_failures: bool,
    pub sounds: bool,
    /// From 0 to 1.
    pub sound_volume: f32,
    pub when_working: StatusAlerts,
    pub when_blocked: StatusAlerts,
    pub when_failed: StatusAlerts,
    pub when_done: StatusAlerts,
    /// A shorter loss of the connection does not show.
    pub connection_grace: Duration,

    /// Sessions, panes and activity are in one list, whatever opens it.
    pub one_switcher: bool,
    /// Ctrl+J and Ctrl+K move in the lists that have a search field.
    pub vim_motions_in_lists: bool,
    pub touchpad_gestures: bool,
    /// After the first key of a sequence, shows what can come next.
    pub sequence_hints: bool,
    pub sequence_hint_delay: Duration,
    /// Shows the mode that is on, and its keys.
    pub mode_hint: bool,
    /// Shows the shortcut of each tab while its modifiers are held.
    pub tab_shortcut_hints: bool,
    pub tab_shortcut_delay: Duration,
    /// Insert Path offers the paths inserted last.
    pub recent_paths: bool,

    pub terminal_font: SharedString,
    pub terminal_font_size: Pixels,
    /// 400 is regular, 700 is bold.
    /// The name of a face, such as `Light`. Empty: the weight chooses.
    pub terminal_font_style: SharedString,
    pub terminal_font_weight: f32,
    /// Added between the lines, as a part of their height.
    pub terminal_line_spacing: f32,
    /// Added between the characters, as a part of their width.
    pub terminal_letter_spacing: f32,
    /// Empty: the terminal font draws that text.
    pub terminal_bold_font: SharedString,
    pub terminal_italic_font: SharedString,
    pub terminal_bold_italic_font: SharedString,
    /// Fonts for what the terminal font does not have, with commas.
    pub terminal_fallback_fonts: SharedString,
    pub terminal_ligatures: bool,
    /// Such as `ss01, cv02 = 3, -calt`.
    pub terminal_font_features: SharedString,
    pub terminal_font_styles: FontStyles,
    /// Draws a bold or an italic from the regular face of a font that does not have one.
    pub terminal_made_up_styles: bool,
    pub improve_contrast: bool,
    /// The text only has the colors of the theme.
    pub force_theme_palette: bool,
    pub bold_bright: BoldBright,

    pub cursor_style: CursorStyle,
    /// Programs cannot change the style.
    pub force_cursor_style: bool,
    pub cursor_blink: CursorBlink,
    /// For [`CursorBlink::Custom`].
    pub cursor_blink_interval: Duration,
    pub cursor_thickness: Pixels,
    pub cursor_rounded: bool,
    /// It slides from one cell to the next.
    pub cursor_smooth: bool,
    /// Behind a cursor that jumps.
    pub cursor_trail: CursorTrail,

    pub smooth_scrolling: bool,
    /// Ctrl and the wheel change the size of the text.
    pub wheel_font_size: bool,
    pub copy_on_selection: bool,
    pub copy_animation: bool,
    pub selection_foreground: SelectionColor,
    pub selection_background: SelectionColor,
    pub selection_rounded: bool,

    /// Programs that read the clipboard.
    pub clipboard_access: Access,
    /// Links that open another app than the browser.
    pub app_links: Access,
    /// The kinds of links that open without a question, with commas: `ssh, vscode`.
    pub trusted_links: SharedString,
    /// With commas: the web origins that can use the Rex server of this computer.
    pub web_origins: SharedString,

    /// The name of the program and its folder, instead of the title that a shell sets.
    pub generated_titles: bool,
    /// Where the shell of a new session starts. Empty: where the server wants.
    pub new_session_folder: SharedString,
    /// Runs in new terminals instead of the shell of the user. Empty: the shell.
    pub shell_command: SharedString,

    pub ssh_agent: SshAgent,
    /// The socket for [`SshAgent::Custom`].
    pub ssh_agent_socket: SharedString,

    pub terminal_padding_x: Pixels,
    pub terminal_padding_y: Pixels,
    pub padding_color: PaddingColor,
    /// The header of the pane takes the color of the program too.
    pub program_color_in_header: bool,
    /// A terminal that opens faster shows nothing meanwhile.
    pub terminal_opening_grace: Duration,
    /// After this long without output, a terminal has failed to open.
    pub terminal_opening_limit: Duration,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            color_scheme: ColorScheme::default(),
            interface_style: InterfaceStyle::default(),
            tint_with_theme: false,
            window_transparency: 0.,
            density: Density::default(),
            animation: AnimationStyle::default(),
            most_frames: MostFrames::default(),

            light_theme: crate::themes::DEFAULT_LIGHT.into(),
            dark_theme: crate::themes::DEFAULT_DARK.into(),
            light_extended_palette: true,
            dark_extended_palette: true,
            follow_omarchy: false,

            toolbar_placement: ToolbarPlacement::default(),
            toolbar_shown: ShownWhen::default(),
            hidden_bar_buttons: SharedString::default(),
            hidden_pane_buttons: SharedString::default(),
            back_forward_buttons: false,
            tabs_fill_space: false,
            tab_icon_count: 5,
            tab_icon_colors: IconColors::default(),
            shell_icon: ShellIcon::default(),
            scroll_blocked_message: true,
            sidebar_width: px(240.),
            sidebar_text_size: px(13.),
            sidebar_swipe: SidebarSwipe::default(),

            pane_headers: ShownWhen::default(),
            pane_highlight: false,
            pane_highlight_color: HighlightColor::default(),
            pane_highlight_opacity: 1.,
            pane_highlight_animation: HighlightAnimation::default(),
            inactive_content_opacity: 0.7,
            inactive_surface_opacity: 0.7,
            autobalance_splits: true,
            minimized_corner: MinimizedCorner::default(),
            quick_terminal: QuickTerminal::default(),
            quick_terminal_host: SharedString::default(),
            focus_follows_mouse: false,
            confirm_close: ConfirmClose::default(),
            just_finished_limit: Duration::from_secs(60),
            undo_close_limit: Duration::from_secs(60),
            close_empty_sessions: true,
            restarts_idle_server: true,

            open_at_login: false,
            window_at_login: true,
            allow_remote_control: false,

            notice_position: NoticePosition::default(),
            notice_duration: Duration::from_secs(5),
            warning_duration: Duration::from_secs(10),
            tab_activity: true,
            idle_in_activity: true,
            activity_grouping: ActivityGrouping::default(),
            system_notifications: true,
            program_notifications: true,
            tells_tailscale_sign_in: true,
            tells_tailscale_approval: true,
            tells_tailscale_failures: true,
            sounds: true,
            sound_volume: 0.6,
            when_working: StatusAlerts {
                notifies: false,
                ..StatusAlerts::with(Sound::None)
            },
            when_blocked: StatusAlerts::with(Sound::Attention),
            when_failed: StatusAlerts::with(Sound::Error),
            when_done: StatusAlerts::with(Sound::Success),
            connection_grace: Duration::from_millis(700),

            one_switcher: false,
            vim_motions_in_lists: true,
            touchpad_gestures: true,
            sequence_hints: true,
            sequence_hint_delay: Duration::from_millis(500),
            mode_hint: true,
            tab_shortcut_hints: true,
            tab_shortcut_delay: Duration::from_millis(500),
            recent_paths: true,

            terminal_font: "JetBrains Mono".into(),
            terminal_font_size: px(13.),
            terminal_font_style: SharedString::default(),
            terminal_font_weight: 400.,
            terminal_line_spacing: 0.,
            terminal_letter_spacing: 0.,
            terminal_bold_font: SharedString::default(),
            terminal_italic_font: SharedString::default(),
            terminal_bold_italic_font: SharedString::default(),
            terminal_fallback_fonts: SharedString::default(),
            terminal_ligatures: true,
            terminal_font_features: SharedString::default(),
            terminal_font_styles: FontStyles::default(),
            terminal_made_up_styles: true,
            improve_contrast: true,
            force_theme_palette: false,
            bold_bright: BoldBright::default(),

            cursor_style: CursorStyle::default(),
            force_cursor_style: false,
            cursor_blink: CursorBlink::default(),
            cursor_blink_interval: Duration::from_millis(600),
            cursor_thickness: px(1.),
            cursor_rounded: false,
            cursor_smooth: false,
            cursor_trail: CursorTrail::default(),

            smooth_scrolling: false,
            wheel_font_size: true,
            copy_on_selection: false,
            copy_animation: true,
            selection_foreground: SelectionColor::default(),
            selection_background: SelectionColor::default(),
            selection_rounded: false,

            clipboard_access: Access::default(),
            app_links: Access::default(),
            trusted_links: SharedString::default(),
            web_origins: SharedString::default(),

            generated_titles: true,
            new_session_folder: SharedString::default(),
            shell_command: SharedString::default(),

            ssh_agent: SshAgent::System,
            ssh_agent_socket: SharedString::default(),

            terminal_padding_x: px(10.),
            terminal_padding_y: px(6.),
            padding_color: PaddingColor::default(),
            program_color_in_header: true,
            terminal_opening_grace: Duration::from_millis(400),
            terminal_opening_limit: Duration::from_secs(10),
        }
    }
}

impl Global for Settings {}

/// The names of a text such as `zoom, close`.
pub fn listed(text: &str) -> impl Iterator<Item = &str> {
    text.split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
}

/// The same text with this name, or without it when it is there.
pub fn toggle_listed(text: &str, name: &str) -> String {
    let others = listed(text).filter(|other| *other != name);
    let added = listed(text).all(|other| other != name).then_some(name);
    others.chain(added).collect::<Vec<_>>().join(", ")
}

impl Settings {
    /// Whether the user has chosen to always open links of this kind.
    pub fn trusts_links(&self, scheme: &str) -> bool {
        listed(&self.trusted_links).any(|trusted| trusted.eq_ignore_ascii_case(scheme))
    }

    pub fn get(cx: &App) -> &Self {
        cx.global::<Self>()
    }

    pub fn shows_bar_button(&self, button: BarButton) -> bool {
        listed(&self.hidden_bar_buttons).all(|name| name != button.name())
    }

    pub fn shows_pane_button(&self, button: PaneButton) -> bool {
        listed(&self.hidden_pane_buttons).all(|name| name != button.name())
    }

    /// How long the cursor stays shown, then hidden. `None`: it does not blink.
    pub fn blink_interval(&self) -> Option<Duration> {
        match self.cursor_blink {
            CursorBlink::Off => None,
            CursorBlink::Slow => Some(Duration::from_millis(900)),
            CursorBlink::Normal => Some(Duration::from_millis(600)),
            CursorBlink::Fast => Some(Duration::from_millis(350)),
            CursorBlink::Custom => Some(self.cursor_blink_interval),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_goes_in_a_list_and_out_of_it() {
        assert_eq!(toggle_listed("", "zoom"), "zoom");
        assert_eq!(toggle_listed("zoom,close", "float"), "zoom, close, float");
        assert_eq!(toggle_listed("zoom, close", "zoom"), "close");
    }
}
