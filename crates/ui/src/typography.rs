//! Text sizes and weights.

use gpui::{FontWeight, Pixels, Styled, px};

pub const UI_FONT: &str = "Inter";

/// The size at which Inter looks like the Mac's font at `points`.
///
/// Inter is wider and has taller small letters, by 4% from 12 points on and by
/// 2% below, where the Mac spaces its letters more.
pub fn ui_font_size(points: f32) -> Pixels {
    let factor = if points < 12. { 0.98 } else { 0.96 };
    px(points * factor)
}

/// What a piece of text is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextRole {
    /// Tabs and rows of the sidebar, the palette and the settings.
    Row,
    SessionName,
    /// Title of an empty view or a card.
    Title,
    /// Host names and pane titles.
    PaneTitle,
    /// Headings in a popup or the sidebar.
    Heading,
    Shortcut,
    /// Subtitles, ages, messages and tooltips.
    Caption,
    Keycap,
}

pub trait Typography: Styled + Sized {
    fn text_role(self, role: TextRole) -> Self {
        let (size, line_height, weight) = match role {
            TextRole::Row => (13., 18., FontWeight::NORMAL),
            TextRole::SessionName => (13., 18., FontWeight::SEMIBOLD),
            TextRole::Title => (15., 20., FontWeight::SEMIBOLD),
            TextRole::PaneTitle => (13., 16., FontWeight::MEDIUM),
            TextRole::Heading => (11., 14., FontWeight::MEDIUM),
            TextRole::Shortcut => (12., 16., FontWeight::NORMAL),
            TextRole::Caption => (11., 14., FontWeight::NORMAL),
            TextRole::Keycap => (10., 12., FontWeight::MEDIUM),
        };
        self.font_family(UI_FONT)
            .text_size(ui_font_size(size))
            .line_height(px(line_height))
            .font_weight(weight)
    }
}

impl<T: Styled> Typography for T {}
