//! The small button of cards, notices and empty views: a word on a pill.

use crate::{TextRole, Theme, Typography};
use gpui::{
    App, Div, ElementId, InteractiveElement, ParentElement, SharedString, Stateful, Styled, div, px,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PillKind {
    Quiet,
    /// Beside the main one.
    Tinted,
    /// What most people want.
    Main,
    /// Something is lost.
    Danger,
}

pub fn pill_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    kind: PillKind,
    cx: &App,
) -> Stateful<Div> {
    let theme = Theme::get(cx);
    let danger = theme.palette.danger;
    let (fill, hovered, text) = match kind {
        PillKind::Quiet => {
            let text = theme.surfaces.text;
            (text.opacity(0.08), text.opacity(0.14), text)
        }
        PillKind::Main => {
            let fill = theme.palette.accent_solid;
            (fill, fill.opacity(0.9), theme.surfaces.on_selection)
        }
        PillKind::Tinted => {
            let accent = theme.palette.accent;
            (accent.opacity(0.18), accent.opacity(0.26), accent)
        }
        PillKind::Danger => (danger.opacity(0.18), danger.opacity(0.28), danger),
    };
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(24.))
        .px(px(10.))
        .rounded(px(12.))
        .bg(fill)
        .hover(move |button| button.bg(hovered))
        .text_role(TextRole::CardButton)
        .text_color(text)
        .child(label.into())
}
