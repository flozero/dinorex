//! Text sizes and weights.

use gpui::{FontWeight, Pixels, SharedString, Styled, Window, px};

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
    NoticeTitle,
    /// The question of a card, what is under it, and its buttons.
    CardTitle,
    CardText,
    CardButton,
    /// Headings in a popup or the sidebar.
    Heading,
    Shortcut,
    /// Subtitles, ages, messages and tooltips.
    Caption,
    Keycap,
}

impl TextRole {
    /// The size, the height of a line and the weight.
    fn shape(self) -> (f32, f32, FontWeight) {
        match self {
            Self::Row => (13., 18., FontWeight::NORMAL),
            Self::SessionName => (13., 18., FontWeight::SEMIBOLD),
            Self::Title => (15., 20., FontWeight::SEMIBOLD),
            Self::PaneTitle => (13., 16., FontWeight::MEDIUM),
            Self::NoticeTitle => (13., 16., FontWeight::SEMIBOLD),
            Self::CardTitle => (13., 16., FontWeight::BOLD),
            Self::CardText => (12., 16., FontWeight::NORMAL),
            Self::CardButton => (13., 16., FontWeight::MEDIUM),
            Self::Heading => (11., 14., FontWeight::MEDIUM),
            Self::Shortcut => (12., 16., FontWeight::NORMAL),
            Self::Caption => (11., 14., FontWeight::NORMAL),
            Self::Keycap => (10., 12., FontWeight::MEDIUM),
        }
    }
}

/// How wide a line of text is, for what must know it before it is drawn.
pub fn text_width(text: &SharedString, role: TextRole, window: &Window) -> Pixels {
    let (size, _, weight) = role.shape();
    let mut style = window.text_style();
    style.font_family = UI_FONT.into();
    style.font_weight = weight;
    let runs = [style.to_run(text.len())];
    let system = window.text_system();
    let line = system.shape_line(text.clone(), ui_font_size(size), &runs, None);
    line.width().ceil()
}

pub trait Typography: Styled + Sized {
    fn text_role(self, role: TextRole) -> Self {
        let (size, line_height, weight) = role.shape();
        self.font_family(UI_FONT)
            .text_size(ui_font_size(size))
            .line_height(px(line_height))
            .font_weight(weight)
    }
}

impl<T: Styled> Typography for T {}
