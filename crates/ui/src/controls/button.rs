//! A pill with a word, for the keyboard too.

use super::{DISABLED, focus_ring};
use crate::{PillKind, pill_button};
use gpui::{
    App, ClickEvent, ElementId, InteractiveElement, IntoElement, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window, prelude::FluentBuilder, px,
};

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, kind: PillKind) -> Button {
    Button {
        id: id.into(),
        label: label.into(),
        kind,
        disabled: false,
        is_large: false,
        on_click: None,
    }
}

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    kind: PillKind,
    disabled: bool,
    is_large: bool,
    on_click: Option<OnClick>,
}

impl Button {
    /// For the buttons of a sheet.
    pub fn large(mut self) -> Self {
        self.is_large = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(f));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let ring = focus_ring(cx);
        let button = pill_button(self.id, self.label, self.kind, cx)
            .when(self.is_large, |button| {
                button.h(px(28.)).px(px(14.)).rounded(px(14.))
            });
        if self.disabled {
            return button.opacity(DISABLED);
        }
        button
            .tab_index(0)
            .focus_visible(|button| button.shadow(ring))
            .when_some(self.on_click, |button, on_click| button.on_click(on_click))
    }
}
