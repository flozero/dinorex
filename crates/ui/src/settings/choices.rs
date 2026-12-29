//! The settings with a fixed list of answers.
//!
//! Each answer has a name for the file and for scripts, and a label for the user:
//!
//! ```ignore
//! choices! {
//!     /// What it is about.
//!     pub enum Density {
//!         #[default]
//!         Comfortable = "comfortable", "Comfortable";
//!         Compact = "compact", "Compact";
//!     }
//! }
//! ```

use super::value::{Choice, Stored};
use crate::Theme;
use crate::color::hue;
use gpui::Hsla;
use serde_json::Value;
use std::time::Duration;

macro_rules! choices {
    ($(
        $(#[$about:meta])*
        pub enum $kind:ident {
            $($(#[$note:meta])* $variant:ident = $name:literal, $label:literal;)+
        }
    )+) => {$(
        $(#[$about])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub enum $kind {
            $($(#[$note])* $variant,)+
        }

        impl $kind {
            pub const ALL: &[Self] = &[$(Self::$variant,)+];
            /// The same, in the same order, as a list shows them.
            pub const CHOICES: &[Choice] = &[$(Choice { name: $name, label: $label },)+];

            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)+
                }
            }
        }

        impl Stored for $kind {
            fn read(value: &Value) -> Option<Self> {
                match value.as_str()? {
                    $($name => Some(Self::$variant),)+
                    _ => None,
                }
            }

            fn write(&self) -> Value {
                self.name().into()
            }
        }
    )+};
}

choices! {
    /// Which program holds the keys of `ssh`.
    pub enum SshAgent {
        #[default]
        System = "system", "The one of the system";
        OnePassword = "1password", "1Password";
        Bitwarden = "bitwarden", "Bitwarden";
        YubikeyAgent = "yubikey_agent", "yubikey-agent";
        GpgAgent = "gpg_agent", "gpg-agent";
        Custom = "custom", "Another one";
    }

    pub enum ColorScheme {
        /// Follows the system.
        #[default]
        Auto = "auto", "Automatic";
        Light = "light", "Light";
        Dark = "dark", "Dark";
    }

    pub enum InterfaceStyle {
        /// Edges that catch the light.
        #[default]
        Glass = "glass", "Glass";
        /// Flat, without them.
        Classic = "classic", "Classic";
    }

    pub enum Density {
        #[default]
        Comfortable = "comfortable", "Comfortable";
        Compact = "compact", "Compact";
    }

    pub enum AnimationStyle {
        #[default]
        Snappy = "snappy", "Snappy";
        /// A spring that goes a little too far and comes back.
        Natural = "natural", "Natural";
        Off = "off", "Off";
    }

    /// The most frames that a window draws in a second.
    pub enum MostFrames {
        #[default]
        Display = "display", "Display";
        F120 = "120", "120";
        F60 = "60", "60";
        F30 = "30", "30";
    }

    pub enum ToolbarPlacement {
        #[default]
        Above = "above", "Above";
        Below = "below", "Below";
        Left = "left", "Left";
        Right = "right", "Right";
    }

    /// What shows or hides the sidebar, with two fingers on the touchpad.
    pub enum SidebarSwipe {
        #[default]
        Swipe = "swipe", "Swipe";
        AltSwipe = "option_swipe", "Alt and swipe";
        Off = "off", "Off";
    }

    /// The tabs whose icons keep their colors. The other icons are grey.
    pub enum IconColors {
        #[default]
        Always = "always", "Always";
        ActivePane = "active_panes", "In the active pane";
        ActiveTab = "active_tabs", "On the active tab";
        Never = "never", "Never";
    }

    /// The colors of the icon of a shell.
    pub enum ShellIcon {
        #[default]
        Own = "default", "Its own";
        Theme = "theme", "Theme";
        Accent = "theme_accent", "Accent";
    }

    /// When the bar of tabs and the headers of panes are on screen.
    pub enum ShownWhen {
        #[default]
        Always = "always_show", "Always";
        /// While the pointer is where they are.
        OnHover = "on_hover", "On hover";
        /// Only for a moment, after the action that reveals them.
        Hidden = "hidden", "Never";
    }

    /// When the space around a terminal takes the colors at the edges of its program.
    pub enum PaddingColor {
        Off = "off", "Never";
        /// When a program that fills the terminal paints all of it.
        #[default]
        Automatic = "automatic", "Automatic";
        Always = "always", "Always";
    }

    /// The buttons beside the tabs. The user can hide each one.
    pub enum BarButton {
        #[default]
        Activity = "activity", "Activity";
        Palette = "palette", "Command Palette";
        NewTab = "new_tab", "New Tab";
    }

    /// The buttons of the headers of panes. The user can hide each one.
    pub enum PaneButton {
        #[default]
        SplitRight = "split_right", "Split Right";
        SplitDown = "split_down", "Split Down";
        Float = "float", "Float Pane";
        Zoom = "zoom", "Zoom Pane";
        Close = "close", "Close Pane";
    }

    /// Accent and text are the ones of the interface, the others the ones of the theme.
    pub enum HighlightColor {
        #[default]
        Accent = "accent", "Accent";
        Red = "red", "Red";
        Blue = "blue", "Blue";
        Green = "green", "Green";
        Yellow = "yellow", "Yellow";
        Cyan = "cyan", "Cyan";
        Magenta = "magenta", "Magenta";
        Text = "text", "Text";
    }

    /// What stands for a host.
    pub enum HostIcon {
        #[default]
        Server = "server", "Server";
        Laptop = "laptop", "Laptop";
        Desktop = "desktop", "Desktop";
        Tower = "tower", "Tower";
        SmallBox = "small_box", "Small Box";
        Cloud = "cloud", "Cloud";
        Globe = "globe", "Globe";
    }

    pub enum HighlightAnimation {
        #[default]
        Fade = "fade", "Fade";
        Move = "move", "Move";
        Off = "off", "Off";
    }

    pub enum ConfirmClose {
        Never = "never", "Never";
        /// Asks while a program is working, waiting or just finished.
        #[default]
        Automatic = "automatic", "Automatic";
        Always = "always", "Always";
    }

    pub enum LastTab {
        #[default]
        CloseSession = "close_session", "Close the session";
        KeepSession = "keep_session", "Keep the session";
    }

    /// Where minimized floating panes line up in a tab.
    pub enum MinimizedCorner {
        TopLeft = "top_left", "Top left";
        TopRight = "top_right", "Top right";
        BottomLeft = "bottom_left", "Bottom left";
        #[default]
        BottomRight = "bottom_right", "Bottom right";
    }

    /// The edge of the screen that the Quick Terminal comes from.
    pub enum QuickEdge {
        #[default]
        Top = "top", "Top";
        Bottom = "bottom", "Bottom";
        Left = "left", "Left";
        Right = "right", "Right";
    }

    /// The screen that the Quick Terminal opens on.
    pub enum QuickScreen {
        #[default]
        Current = "current", "The one in use";
        First = "first", "The first one";
    }

    /// Where notices show in the window.
    pub enum NoticePosition {
        TopLeft = "top_left", "Top left";
        TopCenter = "top_center", "Top center";
        TopRight = "top_right", "Top right";
        BottomLeft = "bottom_left", "Bottom left";
        BottomCenter = "bottom_center", "Bottom center";
        #[default]
        BottomRight = "bottom_right", "Bottom right";
    }

    /// How the list of Activity is sorted.
    pub enum ActivityGrouping {
        #[default]
        Priority = "priority", "What needs you first";
        Session = "session", "By session";
    }

    /// The sound of a status. The desktop's sound theme has the files.
    pub enum Sound {
        #[default]
        None = "none", "No sound";
        Attention = "attention", "Attention";
        Warning = "warning", "Warning";
        Error = "error", "Error";
        Success = "success", "Success";
        Ready = "ready", "Ready";
        Loading = "loading", "Loading";
        Tap = "tap", "Tap";
    }

    /// What happens when a program, or a link of a program, asks for something.
    pub enum Access {
        #[default]
        Ask = "ask", "Ask";
        Always = "always", "Always";
        Never = "never", "Never";
    }

    /// Which of the bold and italic text of programs is drawn that way.
    pub enum FontStyles {
        #[default]
        Both = "both", "Bold and italic";
        BoldOnly = "bold_only", "Only bold";
        ItalicOnly = "italic_only", "Only italic";
        Neither = "neither", "Neither";
    }

    /// When bold text takes the bright version of its color.
    pub enum BoldBright {
        #[default]
        Off = "off", "Never";
        Always = "always", "Always";
        LightThemes = "light_themes", "In light themes";
        DarkThemes = "dark_themes", "In dark themes";
    }

    pub enum CursorBlink {
        Off = "off", "Off";
        Slow = "slow", "Slow";
        #[default]
        Normal = "normal", "Normal";
        Fast = "fast", "Fast";
        /// As long as the interval of the settings.
        Custom = "custom", "Custom";
    }

    pub enum CursorTrail {
        #[default]
        Off = "off", "Off";
        Stretch = "stretch", "Stretch";
        Comet = "comet", "Comet";
    }

    pub enum CursorStyle {
        #[default]
        Block = "block", "Block";
        Bar = "bar", "Bar";
        Underline = "underline", "Underline";
    }

    /// Where a color of the selection comes from.
    pub enum SelectionColor {
        #[default]
        Theme = "theme", "Theme";
        CellForeground = "cell_foreground", "Text color";
        CellBackground = "cell_background", "Background color";
    }
}

impl HighlightColor {
    pub fn color(self, theme: &Theme) -> Hsla {
        let ansi = |index: usize| hue(theme.terminal.ansi[index]);
        match self {
            Self::Accent => theme.palette.accent,
            Self::Red => ansi(1),
            Self::Green => ansi(2),
            Self::Yellow => ansi(3),
            Self::Blue => ansi(4),
            Self::Magenta => ansi(5),
            Self::Cyan => ansi(6),
            Self::Text => theme.palette.content,
        }
    }
}

impl MostFrames {
    /// The time between two frames. `None`: the display decides.
    pub fn interval(self) -> Option<Duration> {
        let frames = match self {
            Self::Display => return None,
            Self::F120 => 120.,
            Self::F60 => 60.,
            Self::F30 => 30.,
        };
        Some(Duration::from_secs_f32(1. / frames))
    }
}

impl FontStyles {
    pub fn bold(self) -> bool {
        matches!(self, Self::Both | Self::BoldOnly)
    }

    pub fn italic(self) -> bool {
        matches!(self, Self::Both | Self::ItalicOnly)
    }
}

impl MinimizedCorner {
    pub fn is_left(self) -> bool {
        matches!(self, Self::TopLeft | Self::BottomLeft)
    }

    pub fn is_top(self) -> bool {
        matches!(self, Self::TopLeft | Self::TopRight)
    }
}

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
