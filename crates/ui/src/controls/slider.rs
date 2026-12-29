//! A number to drag, when its exact value matters less than what it does.

use super::OnChange;
use crate::{Theme, hairline};
use gpui::{
    App, BoxShadow, ElementId, Entity, FocusHandle, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Subscription, Window, black, div, prelude::*, px, relative, white,
};
use gpui_base::slider::{SliderEvent, SliderState};
use gpui_base::{SliderIndicator, SliderThumb, SliderTrack};
use std::ops::RangeInclusive;
use std::rc::Rc;

/// `step`: how far an arrow moves it.
pub fn slider(
    id: impl Into<ElementId>,
    value: f32,
    range: RangeInclusive<f32>,
    step: f32,
) -> Slider {
    Slider {
        id: id.into(),
        value,
        range,
        step,
        name: None,
        on_change: None,
    }
}

#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    value: f32,
    range: RangeInclusive<f32>,
    step: f32,
    name: Option<SharedString>,
    on_change: Option<OnChange<f32>>,
}

/// What stays from one drawing to the next.
struct Held {
    slider: Entity<SliderState>,
    focus: FocusHandle,
    on_change: Option<OnChange<f32>>,
    _changes: Subscription,
}

impl Slider {
    /// For screen readers.
    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Called all along a drag.
    pub fn on_change(mut self, f: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (min, max) = (*self.range.start(), *self.range.end());
        let (value, step) = (self.value, self.step);
        let held = window.use_keyed_state(self.id, cx, |window, cx| {
            let slider = cx.new(|_| {
                let slider = SliderState::new().min(min).max(max).step(step);
                slider.default_value(value)
            });
            let changes =
                cx.subscribe_in(&slider, window, |held: &mut Held, _, event, window, cx| {
                    if let (SliderEvent::Change(value), Some(on_change)) = (event, &held.on_change)
                    {
                        let (value, on_change) = (value.end(), on_change.clone());
                        // The setting can redraw this view: not while it is in use.
                        window.defer(cx, move |window, cx| on_change(value, window, cx));
                    }
                });
            Held {
                slider,
                focus: cx.focus_handle().tab_stop(true),
                on_change: None,
                _changes: changes,
            }
        });
        let on_change = self.on_change;
        held.update(cx, |held, _| held.on_change = on_change);
        let (slider, focus) = (held.read(cx).slider.clone(), held.read(cx).focus.clone());
        // The setting can change without the slider.
        if (slider.read(cx).value().end() - value).abs() > step / 100. {
            slider.update(cx, |slider, cx| slider.set_value(value, window, cx));
        }

        let part = ((value - min) / (max - min)).clamp(0., 1.);
        let theme = Theme::get(cx);
        let has_ring = focus.is_focused(window) && window.last_input_was_keyboard();
        let edge = BoxShadow::new(px(0.), px(0.), black().opacity(0.25));
        let mut shadows = vec![edge.spread_radius(hairline(window))];
        if has_ring {
            shadows.extend(super::focus_ring(cx));
        }
        let (height, thumb) = (px(18.), px(16.));
        let done = div()
            .w(relative(part))
            .h_full()
            .rounded(px(2.))
            .bg(theme.palette.accent_solid);
        // It tells the slider how long it is.
        let line = SliderIndicator::new(&slider)
            .absolute()
            .left_0()
            .top(height / 2. - px(2.))
            .w_full()
            .h(px(4.))
            .rounded(px(2.))
            .bg(theme.surfaces.text.opacity(0.15))
            .child(done);
        let thumb = SliderThumb::new(&slider)
            .absolute()
            .top((height - thumb) / 2.)
            .left(relative(part))
            .ml(-thumb / 2.)
            .size(thumb)
            .rounded(thumb / 2.)
            .bg(white())
            .shadow(shadows);
        let track = SliderTrack::new(&slider)
            .relative()
            .w_full()
            .h(height)
            .child(line)
            .child(thumb);
        gpui_base::Slider::new(&slider)
            .horizontal()
            .track_focus(&focus)
            .when_some(self.name, |slider, name| slider.accessibility_label(name))
            .w(px(160.))
            .px(px(8.))
            .child(track)
    }
}
