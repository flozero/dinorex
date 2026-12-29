//! A few colors side by side, as round samples.

use super::{OnChange, focus_ring};
use crate::{Theme, Tooltip};
use gpui::{
    App, BoxShadow, ElementId, Hsla, IntoElement, KeyDownEvent, ParentElement, RenderOnce,
    SharedString, Styled, Window, div, prelude::*, px,
};
use std::rc::Rc;

/// `selected` is the place of the color in the list.
pub fn swatches(
    id: impl Into<ElementId>,
    colors: impl IntoIterator<Item = (impl Into<SharedString>, Hsla)>,
    selected: usize,
) -> Swatches {
    let colors = colors.into_iter();
    Swatches {
        id: id.into(),
        colors: colors.map(|(name, color)| (name.into(), color)).collect(),
        selected,
        on_change: None,
    }
}

#[derive(IntoElement)]
pub struct Swatches {
    id: ElementId,
    colors: Vec<(SharedString, Hsla)>,
    selected: usize,
    on_change: Option<OnChange<usize>>,
}

impl Swatches {
    pub fn on_change(mut self, f: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Swatches {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let surfaces = &Theme::get(cx).surfaces;
        let (around, card) = (surfaces.text.opacity(0.7), surfaces.page_card);
        let (selected, last) = (self.selected, self.colors.len().saturating_sub(1));
        let on_change = self.on_change.unwrap_or_else(|| Rc::new(|_, _, _| {}));
        let samples = self.colors.into_iter().enumerate();
        let samples = samples.map(|(index, (name, color))| {
            let on_change = on_change.clone();
            let ring =
                |color, width| BoxShadow::new(px(0.), px(0.), color).spread_radius(px(width));
            div()
                .id(index)
                .size(px(16.))
                .rounded(px(8.))
                .bg(color)
                .when(index == selected, |sample| {
                    // A ring that does not touch the color.
                    sample.shadow(vec![ring(around, 3.5), ring(card, 2.)])
                })
                .tooltip(Tooltip::new(name).build())
                .on_click(move |_, window, cx| on_change(index, window, cx))
        });
        let samples: Vec<_> = samples.collect();
        div()
            .id(self.id)
            .flex()
            .gap(px(9.))
            .p(px(4.))
            .rounded(px(12.))
            .tab_index(0)
            .focus_visible(|group| group.shadow(focus_ring(cx)))
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let next = match event.keystroke.key.as_str() {
                    "left" => selected.saturating_sub(1),
                    "right" => (selected + 1).min(last),
                    _ => return,
                };
                cx.stop_propagation();
                if next != selected {
                    on_change(next, window, cx);
                }
            })
            .children(samples)
    }
}
