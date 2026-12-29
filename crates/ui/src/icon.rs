//! The icons, from Lucide (assets/icons/LICENSE), drawn with a thinner stroke.

use gpui::{Pixels, SharedString, Styled, Svg, svg};

macro_rules! icons {
    ($($name:ident => $file:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Icon {
            $($name,)*
        }

        impl Icon {
            pub const ALL: &[Self] = &[$(Self::$name,)*];

            fn file(self) -> &'static str {
                match self {
                    $(Self::$name => $file,)*
                }
            }

            fn bytes(self) -> &'static [u8] {
                match self {
                    $(Self::$name => include_bytes!(concat!("../assets/icons/", $file, ".svg")),)*
                }
            }
        }
    };
}

icons! {
    Activity => "eye",
    ActivityOpen => "eye-filled",
    Check => "check",
    ChevronDown => "chevron-down",
    ChevronRight => "chevron-right",
    ChevronUp => "chevron-up",
    Close => "x",
    Command => "command",
    Done => "circle-check",
    Filter => "list-filter",
    Float => "picture-in-picture-2",
    Globe => "globe",
    Info => "info",
    Laptop => "laptop",
    Minus => "minus",
    Move => "move",
    Plus => "plus",
    Restore => "minimize-2",
    Search => "search",
    Server => "server",
    Session => "gallery-vertical-end",
    Sidebar => "panel-left",
    SplitDown => "rows-2",
    SplitRight => "columns-2",
    Terminal => "square-terminal",
    Warning => "triangle-alert",
    Zoom => "maximize-2",
}

impl Icon {
    /// The icon as an element. It takes the color of `text_color`.
    pub fn view(self, size: Pixels) -> Svg {
        svg().path(self.path()).flex_none().size(size)
    }

    fn path(self) -> SharedString {
        format!("icons/{}.svg", self.file()).into()
    }

    pub(crate) fn load(path: &str) -> Option<&'static [u8]> {
        let icon = Self::ALL.iter().find(|icon| icon.path() == path)?;
        Some(icon.bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_found_by_its_path() {
        for icon in Icon::ALL {
            let svg = Icon::load(&icon.path()).expect("known path");
            assert!(svg.starts_with(b"<!-- @license lucide"), "{icon:?}");
        }
        assert!(Icon::load("icons/unknown.svg").is_none());
    }
}
