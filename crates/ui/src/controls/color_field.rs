//! A color: a sample that opens three sliders, and its number to type.

use super::{slider, text_box};
use crate::color::{hex, hue};
use crate::{Elevation, Target, TextRole, Theme, Typography, popup};
use gpui::{
    Anchor, AppContext, Context, Entity, EventEmitter, FocusHandle, Hsla, IntoElement,
    KeyDownEvent, MouseDownEvent, ParentElement, Render, Styled, Subscription, Window, anchored,
    deferred, div, prelude::*, px,
};
use gpui_base::FocusTrapElement;
use gpui_base::input::{InputEvent, InputState};

/// The user chose this color, `0xRRGGBB`. It comes all along a drag.
pub struct ColorPicked(pub u32);

pub struct ColorField {
    /// The hue of a grey stays while the user moves the other sliders.
    color: Hsla,
    text: Entity<InputState>,
    is_open: bool,
    sample: Target,
    sample_focus: FocusHandle,
    /// Tab stays in the panel while it is open.
    panel_focus: FocusHandle,
    _events: Subscription,
}

impl EventEmitter<ColorPicked> for ColorField {}

impl ColorField {
    pub fn new(color: u32, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let text = cx.new(|cx| InputState::new(window, cx).default_value(shown(color)));
        let events = cx.subscribe_in(&text, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } | InputEvent::Blur => this.commit(window, cx),
            _ => {}
        });
        Self {
            color: hue(color),
            text,
            is_open: false,
            sample: Target::default(),
            sample_focus: cx.focus_handle().tab_stop(true),
            panel_focus: cx.focus_handle(),
            _events: events,
        }
    }

    /// Shows a color that changed somewhere else.
    pub fn set_color(&mut self, color: u32, window: &mut Window, cx: &mut Context<Self>) {
        if hex(self.color) != color {
            self.color = hue(color);
            self.write(window, cx);
        }
    }

    fn write(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = shown(hex(self.color));
        self.text
            .update(cx, |state, cx| state.set_value(text, window, cx));
        cx.notify();
    }

    fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = read(&self.text.read(cx).value());
        let typed = typed.filter(|typed| *typed != hex(self.color));
        match typed {
            Some(typed) => self.choose(hue(typed), window, cx),
            None => self.write(window, cx),
        }
    }

    fn choose(&mut self, color: Hsla, window: &mut Window, cx: &mut Context<Self>) {
        self.color = color;
        self.write(window, cx);
        cx.emit(ColorPicked(hex(color)));
    }

    fn sliders(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let color = self.color;
        type Part = (&'static str, f32, fn(&mut Hsla, f32));
        let parts: [Part; 3] = [
            ("Hue", color.h, |color, value| color.h = value),
            ("Saturation", color.s, |color, value| color.s = value),
            ("Lightness", color.l, |color, value| color.l = value),
        ];
        let rows = parts.map(|(name, value, set)| {
            let choose = cx.listener(move |this, value: &f32, window, cx| {
                let mut color = this.color;
                set(&mut color, *value);
                this.choose(color, window, cx);
            });
            let slider = slider(name, value, 0. ..=1., 0.01)
                .name(name)
                .on_change(move |value, window, cx| choose(&value, window, cx));
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .h(px(24.))
                .child(name)
                .child(slider)
        });
        let sample = self.sample.clone();
        let card = popup(Elevation::Popup, window, cx)
            .rounded(px(12.))
            .occlude()
            .p(px(12.))
            .text_role(TextRole::CardText)
            .on_mouse_down_out(cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                // The sample closes it by itself.
                let is_sample = sample
                    .bounds()
                    .is_some_and(|it| it.contains(&event.position));
                if !is_sample {
                    this.is_open = false;
                    cx.notify();
                }
            }))
            .children(rows)
            .focus_trap("sliders", &self.panel_focus);
        let card = anchored()
            .anchor(Anchor::TopRight)
            .snap_to_window_with_margin(px(8.))
            .child(card);
        div()
            .absolute()
            .right_0()
            .top(px(26.))
            .child(deferred(card).with_priority(1))
    }
}

impl Render for ColorField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let edge = Theme::get(cx).surfaces.text.opacity(0.2);
        let sample = div()
            .id("sample")
            .size(px(22.))
            .rounded(px(5.))
            .bg(self.color)
            .border_1()
            .border_color(edge)
            .track_focus(&self.sample_focus)
            .focus_visible(|sample| sample.shadow(super::focus_ring(cx)))
            .on_click(cx.listener(|this, _, window, cx| {
                this.is_open = !this.is_open;
                if this.is_open {
                    this.panel_focus.focus(window, cx);
                }
                cx.notify();
            }))
            .child(self.sample.mark());
        let sliders = self.is_open.then(|| self.sliders(window, cx));
        div()
            .relative()
            .flex()
            .items_center()
            .gap(px(6.))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.is_open && event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.is_open = false;
                    this.sample_focus.focus(window, cx);
                    cx.notify();
                }
            }))
            .child(sample)
            .children(sliders)
            .child(text_box(&self.text, px(72.), window, cx))
    }
}

fn shown(color: u32) -> String {
    format!("#{color:06x}")
}

fn read(text: &str) -> Option<u32> {
    crate::themes::color_of(text)
}
