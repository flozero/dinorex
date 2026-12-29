//! A few choices side by side. For more than four, or long ones, use a menu.

use super::{OnChange, focus_ring};
use crate::{TextRole, Theme, Typography};
use gpui::{
    App, ElementId, IntoElement, KeyDownEvent, ParentElement, RenderOnce, SharedString, Styled,
    Window, div, prelude::*, px,
};
use std::rc::Rc;

/// `selected` is the place of the choice in `labels`.
pub fn segmented(
    id: impl Into<ElementId>,
    labels: impl IntoIterator<Item = impl Into<SharedString>>,
    selected: usize,
) -> Segmented {
    Segmented {
        id: id.into(),
        labels: labels.into_iter().map(Into::into).collect(),
        selected,
        on_change: None,
    }
}

#[derive(IntoElement)]
pub struct Segmented {
    id: ElementId,
    labels: Vec<SharedString>,
    selected: usize,
    on_change: Option<OnChange<usize>>,
}

impl Segmented {
    pub fn on_change(mut self, f: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Segmented {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::get(cx);
        let surfaces = &theme.surfaces;
        let (fill, text, quiet) = (
            surfaces.text.opacity(0.16),
            surfaces.text,
            surfaces.text_secondary,
        );
        let (selected, last) = (self.selected, self.labels.len().saturating_sub(1));
        let on_change = self.on_change.unwrap_or_else(|| Rc::new(|_, _, _| {}));
        let parts = self.labels.into_iter().enumerate().map(|(index, label)| {
            let on_change = on_change.clone();
            let is_selected = index == selected;
            div()
                .id(index)
                .flex()
                .items_center()
                .h(px(20.))
                .px(px(10.))
                .rounded(px(10.))
                .text_color(if is_selected { text } else { quiet })
                .when(is_selected, |part| part.bg(fill))
                .hover(|part| part.text_color(text))
                .on_click(move |_, window, cx| on_change(index, window, cx))
                .child(label)
        });
        let parts: Vec<_> = parts.collect();
        div()
            .id(self.id)
            .flex()
            .p(px(2.))
            .rounded(px(12.))
            .bg(surfaces.text.opacity(0.06))
            .text_role(TextRole::CardText)
            .tab_index(0)
            .focus_visible(|group| group.shadow(focus_ring(cx)))
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let next = match event.keystroke.key.as_str() {
                    "left" => selected.saturating_sub(1),
                    "right" => (selected + 1).min(last),
                    "home" => 0,
                    "end" => last,
                    _ => return,
                };
                cx.stop_propagation();
                if next != selected {
                    on_change(next, window, cx);
                }
            })
            .children(parts)
    }
}
