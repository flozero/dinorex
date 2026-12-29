//! The icons, from Lucide (assets/icons/LICENSE).
//!
//! `Icon` is for buttons and menus, with a thin stroke. `Glyph` stands for a program,
//! with a stroke that stays visible on a small tile.

use gpui::{Pixels, SharedString, Styled, Svg, svg};

macro_rules! svg_set {
    ($set:ident in $folder:literal { $($name:ident => $file:literal,)* }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $set {
            $($name,)*
        }

        impl $set {
            pub const ALL: &[Self] = &[$(Self::$name,)*];

            fn path(self) -> SharedString {
                match self {
                    $(Self::$name => concat!($folder, "/", $file, ".svg").into(),)*
                }
            }

            fn bytes(self) -> &'static [u8] {
                match self {
                    $(Self::$name => include_bytes!(concat!("../assets/", $folder, "/", $file, ".svg")),)*
                }
            }

            /// The icon as an element. It takes the color of `text_color`.
            pub fn view(self, size: Pixels) -> Svg {
                svg().path(self.path()).flex_none().size(size)
            }

            pub(crate) fn load(path: &str) -> Option<&'static [u8]> {
                let icon = Self::ALL.iter().find(|icon| icon.path() == path)?;
                Some(icon.bytes())
            }
        }
    };
}

svg_set! { Icon in "icons" {
    Activity => "eye",
    Branch => "git-branch",
    Check => "check",
    ChevronDown => "chevron-down",
    ChevronLeft => "chevron-left",
    ChevronRight => "chevron-right",
    ChevronUp => "chevron-up",
    ChevronsUpDown => "chevrons-up-down",
    ClearText => "circle-x",
    Clock => "clock",
    Close => "x",
    Code => "code",
    Command => "command",
    Copy => "copy",
    Database => "database",
    Dice => "dices",
    Document => "file-text",
    Done => "circle-check",
    DoneFilled => "circle-check-filled",
    Edit => "pencil",
    Filter => "filter-circle",
    Float => "float",
    Folder => "folder",
    Gear => "settings",
    Globe => "globe",
    GoToFilled => "circle-arrow-right-filled",
    HostPlus => "globe-plus",
    Info => "info",
    InfoFilled => "circle-info-filled",
    Link => "link",
    Microphone => "mic",
    More => "ellipsis",
    Move => "move",
    Open => "external-link",
    Package => "package",
    Person => "user",
    Plug => "plug",
    Plus => "plus",
    Remove => "trash-2",
    Reset => "rotate-ccw",
    Restore => "restore",
    Retry => "rotate-cw",
    Search => "search",
    Server => "server",
    Session => "gallery-vertical-end",
    SessionPlus => "session-plus",
    Sidebar => "panel-left",
    Speaker => "volume-2",
    SplitDown => "split-down",
    SplitRight => "split-right",
    Star => "star",
    Tag => "tag",
    Terminal => "square-terminal",
    Warning => "triangle-alert",
    WarningFilled => "triangle-alert-filled",
    Zoom => "zoom",
}}

svg_set! { Glyph in "glyphs" {
    Agent => "bot",
    Archive => "archive",
    Asterisk => "asterisk",
    Bell => "bell",
    Bird => "bird",
    Blocks => "blocks",
    Bolt => "zap",
    Book => "book-open",
    Boxes => "boxes",
    Braces => "braces",
    Branch => "git-branch",
    Bug => "bug",
    Calculator => "calculator",
    Cat => "cat",
    Chart => "chart-spline",
    Chip => "cpu",
    Cloud => "cloud",
    Code => "code",
    Coffee => "coffee",
    Container => "container",
    Database => "database",
    Disk => "hard-drive",
    Document => "file-text",
    Download => "download",
    Feather => "feather",
    File => "file-pen-line",
    Files => "folder-tree",
    Flame => "flame",
    Flask => "flask-conical",
    Game => "gamepad-2",
    Gear => "cog",
    Gem => "gem",
    Globe => "globe",
    Graph => "activity",
    Hammer => "hammer",
    Hash => "hash",
    Hexagon => "hexagon",
    Image => "image",
    Key => "key-round",
    Keyboard => "keyboard",
    Layers => "layers",
    Log => "scroll-text",
    Mail => "mail",
    Message => "message-circle",
    Moon => "moon",
    Mountain => "mountain",
    Music => "music",
    Network => "network",
    Notebook => "notebook-pen",
    Orbit => "orbit",
    Package => "package",
    Paint => "paintbrush",
    Palette => "palette",
    Panes => "layout-panel-left",
    Pen => "pen-tool",
    Phone => "smartphone",
    Pi => "pi",
    Pilcrow => "pilcrow",
    Play => "play",
    Ring => "circle-dot",
    Rocket => "rocket",
    Search => "search",
    Server => "server",
    Shield => "shield-check",
    Shrimp => "shrimp",
    Sliders => "sliders-horizontal",
    Snowflake => "snowflake",
    Sparkles => "sparkles",
    Sync => "refresh-cw",
    Table => "table",
    Tabs => "panels-top-left",
    Terminal => "terminal",
    Timer => "timer",
    Train => "train-front",
    Tree => "trees",
    Triangle => "triangle",
    Type => "type",
    Wind => "wind",
    Window => "app-window",
    Workflow => "workflow",
    Worm => "worm",
}}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_found_by_its_path() {
        for icon in Icon::ALL {
            let svg = Icon::load(&icon.path()).expect("known path");
            assert!(svg.starts_with(b"<!-- @license lucide"), "{icon:?}");
        }
        for glyph in Glyph::ALL {
            let svg = Glyph::load(&glyph.path()).expect("known path");
            assert!(svg.starts_with(b"<!-- @license lucide"), "{glyph:?}");
        }
        assert!(Icon::load("icons/unknown.svg").is_none());
    }
}
