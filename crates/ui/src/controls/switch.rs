//! On or off.

use super::{DISABLED, OnChange, focus_ring};
use crate::{Motion, Settings, Theme};
use gpui::{
    App, ElementId, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window, div,
    prelude::*, px, white,
};
use gpui_base::motion::transition;
use std::rc::Rc;

pub fn switch(id: impl Into<ElementId>, on: bool) -> Switch {
    Switch {
        id: id.into(),
        on,
        name: None,
        disabled: false,
        on_change: None,
    }
}

#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    on: bool,
    name: Option<SharedString>,
    disabled: bool,
    on_change: Option<OnChange<bool>>,
}

impl Switch {
    /// For screen readers.
    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_change(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (width, height, inset) = (px(36.), px(16.), px(2.));
        let thumb = px(20.);
        let on = transition(
            (self.id.clone(), "on"),
            if self.on { 1. } else { 0. },
            Motion::Hover.transition(Settings::get(cx).animation),
            window,
            cx,
        );
        let theme = Theme::get(cx);
        let off_fill = theme.surfaces.text.opacity(0.2);
        let fill = theme.palette.accent_solid.opacity(on);
        let thumb = div()
            .absolute()
            .top(inset)
            .left(inset + (width - inset * 2. - thumb) * on)
            .w(thumb)
            .h(height - inset * 2.)
            .rounded(height / 2.)
            .bg(white());
        let track = div()
            .relative()
            .size_full()
            .rounded(height / 2.)
            .bg(fill)
            .child(thumb);
        gpui_base::Switch::new(self.id)
            .checked(self.on)
            .disabled(self.disabled)
            .when_some(self.name, |switch, name| switch.accessibility_label(name))
            .when_some(self.on_change, |switch, on_change| {
                switch.on_change(move |on, _, window, cx| on_change(on, window, cx))
            })
            .w(width)
            .h(height)
            .rounded(height / 2.)
            .bg(off_fill)
            .when(self.disabled, |switch| switch.opacity(DISABLED))
            .focus_visible(|switch| switch.shadow(focus_ring(cx)))
            .child(track)
    }
}
