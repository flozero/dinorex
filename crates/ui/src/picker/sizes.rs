//! The sizes of each kind of picker.

use gpui::{Pixels, px};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The command palette, near the top of the window.
    Palette,
    /// The same, wider, for sessions, tabs and panes.
    Switcher,
    /// A list under a button. The caller places it.
    Popup,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sizes {
    /// The least and the most. They differ for a list that is as wide as its rows.
    pub width: (Pixels, Pixels),
    /// From the top of the window. `None` when the caller places the picker.
    pub top: Option<Pixels>,
    pub radius: Pixels,
    /// Around the field and the rows.
    pub inset: Pixels,
    pub field: Pixels,
    pub field_radius: Pixels,
    pub field_icon: Pixels,
    /// From the left of the field to its icon, and from the icon to the text.
    pub field_icon_x: Pixels,
    pub field_gap: Pixels,
    /// The line of the pills, when the page has some.
    pub scopes: Pixels,
    /// Between the field and the list. The list has `inset` more above its first row.
    pub list_gap: Pixels,
    /// The most for the list and the footer.
    pub list_height: Pixels,
    pub row: Pixels,
    pub row_with_subtitle: Pixels,
    pub row_radius: Pixels,
    /// From the sides of a row to what it shows.
    pub row_padding: Pixels,
    /// From the left of a row to its title, when the rows have an icon, a tile or a tick.
    pub title_after_icon: Pixels,
    /// The same after the tile of a program, that is wider.
    pub title_after_tile: Pixels,
    pub heading: Pixels,
    pub line: Pixels,
    pub footer: Pixels,
    /// The height of the list when it has only a message.
    pub message: Pixels,
}

/// What stays free between the picker and the edges of the window.
pub const SIDE_MARGIN: Pixels = px(10.);
pub const BOTTOM_MARGIN: Pixels = px(40.);

impl Kind {
    pub fn sizes(self) -> Sizes {
        let palette = Sizes {
            width: (px(330.), px(330.)),
            top: Some(px(76.)),
            radius: px(16.),
            inset: px(5.),
            field: px(30.),
            field_radius: px(15.),
            field_icon: px(16.),
            field_icon_x: px(8.),
            field_gap: px(7.),
            scopes: px(34.),
            list_gap: px(5.),
            list_height: px(460.),
            row: px(28.),
            row_with_subtitle: px(42.),
            row_radius: px(10.),
            row_padding: px(10.),
            title_after_icon: px(31.),
            title_after_tile: px(41.),
            heading: px(24.),
            line: px(9.),
            footer: px(35.),
            message: px(48.),
        };
        match self {
            Self::Palette => palette,
            Self::Switcher => Sizes {
                width: (px(520.), px(520.)),
                title_after_icon: px(41.),
                heading: px(29.),
                ..palette
            },
            Self::Popup => Sizes {
                width: (px(190.), px(360.)),
                top: None,
                radius: px(14.),
                inset: px(6.),
                field: px(26.),
                field_radius: px(8.),
                field_icon: px(13.),
                field_icon_x: px(5.5),
                field_gap: px(10.5),
                list_gap: px(0.),
                row_radius: px(8.),
                title_after_icon: px(29.),
                heading: px(22.),
                ..palette
            },
        }
    }

    /// The check of the current item is on the left in a small list, on the right elsewhere.
    pub fn checks_on_left(self) -> bool {
        self == Self::Popup
    }
}
