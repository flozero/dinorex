//! The label that shows when the pointer rests on a button.

use crate::{Elevation, TextRole, Theme, Typography, keycap, popup};
use gpui::{
    AnyView, App, AppContext, Context, IntoElement, ParentElement, Render, SharedString, Styled,
    Window, div, prelude::FluentBuilder, px,
};

#[derive(Clone)]
pub struct Tooltip {
    text: SharedString,
    shortcut: Option<SharedString>,
}

impl Tooltip {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            shortcut: None,
        }
    }

    pub fn shortcut(mut self, shortcut: Option<SharedString>) -> Self {
        self.shortcut = shortcut;
        self
    }

    /// Give it to `.tooltip(…)` of an element.
    pub fn build(self) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        move |_, cx| cx.new(|_| self.clone()).into()
    }
}

impl Render for Tooltip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = popup(Elevation::Tooltip, window, cx)
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(27.))
            .px(px(8.))
            .text_role(TextRole::Caption)
            .text_color(Theme::get(cx).surfaces.text)
            .child(self.text.clone())
            .when_some(self.shortcut.clone(), |label, keys| {
                label.pr(px(5.)).child(keycap(keys, cx))
            });
        // The space keeps the label clear of the pointer, and its shadow visible.
        div()
            .pt(px(14.))
            .pl(px(4.))
            .pr(px(12.))
            .pb(px(12.))
            .child(label)
    }
}
