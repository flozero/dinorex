//! Text sizes and weights.

use gpui::{Font, FontFallbacks, FontWeight, Pixels, SharedString, Styled, Window, font, px};

pub const UI_FONT: &str = "Inter";
/// The icons of Nerd Fonts, for titles and prompts. `dinorex-term-view` loads it.
pub const ICON_FONT: &str = "Symbols Nerd Font";

/// Without a named font for the icons, the system takes any font that has something else there.
fn ui_font() -> Font {
    let mut font = font(UI_FONT);
    font.fallbacks = Some(FontFallbacks::from_fonts(vec![ICON_FONT.into()]));
    font
}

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
    PaneTitle,
    NoticeTitle,
    /// The question of a card, what is under it, and its buttons.
    CardTitle,
    CardText,
    CardButton,
    /// The heading of a host, in the sidebar.
    HostName,
    /// Headings in a popup or the sidebar.
    Heading,
    Shortcut,
    /// The name of a page, in the field of a picker.
    Chip,
    /// Under the title of a row, in the activity.
    Detail,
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
            Self::HostName => (12., 16., FontWeight::MEDIUM),
            Self::Heading => (11., 14., FontWeight::MEDIUM),
            Self::Shortcut => (12., 16., FontWeight::NORMAL),
            Self::Chip => (12., 16., FontWeight::SEMIBOLD),
            Self::Detail => (11.5, 15., FontWeight::NORMAL),
            Self::Caption => (11., 14., FontWeight::NORMAL),
            Self::Keycap => (10., 12., FontWeight::MEDIUM),
        }
    }

    pub fn size(self) -> Pixels {
        ui_font_size(self.shape().0)
    }

    pub fn line_height(self) -> Pixels {
        px(self.shape().1)
    }
}

/// How wide a line of text is, for what must know it before it is drawn.
pub fn text_width(text: &SharedString, role: TextRole, window: &Window) -> Pixels {
    let (size, _, weight) = role.shape();
    let mut style = window.text_style();
    style.font_family = UI_FONT.into();
    style.font_fallbacks = ui_font().fallbacks;
    style.font_weight = weight;
    let runs = [style.to_run(text.len())];
    let system = window.text_system();
    let line = system.shape_line(text.clone(), ui_font_size(size), &runs, None);
    line.width().ceil()
}

pub trait Typography: Styled + Sized {
    fn text_role(self, role: TextRole) -> Self {
        let (size, line_height, weight) = role.shape();
        self.font(ui_font())
            .text_size(ui_font_size(size))
            .line_height(px(line_height))
            .font_weight(weight)
    }
}

impl<T: Styled> Typography for T {}
