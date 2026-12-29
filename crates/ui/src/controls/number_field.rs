//! A number to type, with two small buttons. A drag up or down on them changes it too.

use super::text_box;
use crate::settings::list::Range;
use crate::{Icon, Theme};
use gpui::{
    AppContext, Context, CursorStyle, Entity, EventEmitter, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels,
    Render, StatefulInteractiveElement, Styled, Subscription, Window, canvas, div, px,
};
use gpui_base::input::{InputEvent, InputState};

/// How far the pointer goes for one step.
const STEP: Pixels = px(4.);

/// The user chose this value. It is in the range.
pub struct NumberChanged(pub f64);

/// Up and Down change the number by a step. What is typed counts after Enter, or when the focus
/// leaves. Something that is not a number goes back to the last value.
pub struct NumberField {
    value: f64,
    range: Range,
    text: Entity<InputState>,
    drag: Option<Drag>,
    _events: Subscription,
}

/// The pointer is held on the buttons.
struct Drag {
    from: Pixels,
    value: f64,
    /// It has changed the number: the release is no click.
    has_moved: bool,
}

impl EventEmitter<NumberChanged> for NumberField {}

impl NumberField {
    pub fn new(value: f64, range: Range, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let text = cx.new(|cx| InputState::new(window, cx).default_value(shown(value, range)));
        let events = cx.subscribe_in(&text, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } | InputEvent::Blur => this.commit(window, cx),
            _ => {}
        });
        Self {
            value,
            range,
            text,
            drag: None,
            _events: events,
        }
    }

    /// Shows a value that changed somewhere else.
    pub fn set_value(&mut self, value: f64, window: &mut Window, cx: &mut Context<Self>) {
        if self.value != value {
            self.value = value;
            self.write(window, cx);
        }
    }

    fn write(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = shown(self.value, self.range);
        self.text
            .update(cx, |state, cx| state.set_value(text, window, cx));
        cx.notify();
    }

    fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = read(&self.text.read(cx).value(), self.range);
        self.choose(typed.unwrap_or(self.value), window, cx);
    }

    fn step(&mut self, steps: f64, window: &mut Window, cx: &mut Context<Self>) {
        let from = read(&self.text.read(cx).value(), self.range).unwrap_or(self.value);
        self.choose(stepped(from, steps, self.range), window, cx);
    }

    fn drag_to(&mut self, y: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = &mut self.drag else {
            return;
        };
        let steps = ((drag.from - y) / STEP).trunc();
        drag.has_moved |= steps != 0.;
        if drag.has_moved {
            let value = stepped(drag.value, steps.into(), self.range);
            self.choose(value, window, cx);
        }
    }

    /// Follows the pointer wherever it goes, until the release.
    fn follow_drag(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        self.drag.as_ref()?;
        let (moves, ends) = (cx.entity(), cx.entity());
        let paint = move |_, _, window: &mut Window, _: &mut gpui::App| {
            window.set_window_cursor_style(CursorStyle::ResizeUpDown);
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase.capture() {
                    let y = event.position.y;
                    moves.update(cx, |this, cx| this.drag_to(y, window, cx));
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                // After the click of the buttons.
                if phase.bubble() {
                    let ends = ends.clone();
                    cx.defer(move |cx| {
                        ends.update(cx, |this, cx| {
                            this.drag = None;
                            cx.notify();
                        })
                    });
                }
            });
        };
        Some(canvas(|_, _, _| (), paint).absolute())
    }

    fn choose(&mut self, value: f64, window: &mut Window, cx: &mut Context<Self>) {
        let is_new = self.value != value;
        self.value = value;
        self.write(window, cx);
        if is_new {
            cx.emit(NumberChanged(value));
        }
    }
}

impl Render for NumberField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let color = Theme::get(cx).surfaces.text_secondary;
        let hovered = Theme::get(cx).surfaces.button_hover;
        let arrow = |id: &'static str, icon: Icon, steps: f64, cx: &mut Context<Self>| {
            div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .w(px(16.))
                .h(px(11.))
                .rounded(px(3.))
                .hover(|arrow| arrow.bg(hovered))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if !this.drag.as_ref().is_some_and(|drag| drag.has_moved) {
                        this.step(steps, window, cx);
                    }
                }))
                .child(icon.view(px(10.)).text_color(color))
        };
        let up = arrow("more", Icon::ChevronUp, 1., cx);
        let down = arrow("less", Icon::ChevronDown, -1., cx);
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            // Before the field, where they go to the ends of the text.
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let steps = match event.keystroke.key.as_str() {
                    "up" => 1.,
                    "down" => -1.,
                    "pageup" => 10.,
                    "pagedown" => -10.,
                    _ => return,
                };
                cx.stop_propagation();
                this.step(steps, window, cx);
            }))
            .child(text_box(&self.text, px(64.), window, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, _, cx| {
                            this.drag = Some(Drag {
                                from: event.position.y,
                                value: this.value,
                                has_moved: false,
                            });
                            cx.notify();
                        }),
                    )
                    .child(up)
                    .child(down)
                    .children(self.follow_drag(cx)),
            )
    }
}

/// `%` is for parts: 0.2 is `20 %`.
fn factor(range: Range) -> f64 {
    if range.unit == "%" { 100. } else { 1. }
}

fn shown(value: f64, range: Range) -> String {
    let value = (value * factor(range) * 100.).round() / 100.;
    format!("{value} {}", range.unit).trim().to_owned()
}

/// With or without the unit, with a comma or a point.
fn read(text: &str, range: Range) -> Option<f64> {
    let text = text.trim().trim_end_matches(range.unit).trim();
    let value: f64 = text.replace(',', ".").parse().ok()?;
    let value = value / factor(range);
    value.is_finite().then(|| value.clamp(range.min, range.max))
}

/// On the steps counted from the least value.
fn stepped(from: f64, steps: f64, range: Range) -> f64 {
    let place = ((from - range.min) / range.step).round() + steps;
    let value = (range.min + place * range.step).clamp(range.min, range.max);
    (value * 1000.).round() / 1000.
}

#[cfg(test)]
mod tests {
    use super::*;

    const PART: Range = Range {
        min: -0.2,
        max: 1.,
        step: 0.05,
        unit: "%",
    };
    const SIZE: Range = Range {
        min: 6.,
        max: 72.,
        step: 1.,
        unit: "pt",
    };

    #[test]
    fn numbers_are_read_as_they_are_shown() {
        for (value, range, text) in [(0.15, PART, "15 %"), (13., SIZE, "13 pt")] {
            assert_eq!(shown(value, range), text);
            assert_eq!(read(text, range), Some(value));
        }
        assert_eq!(read(" 13,5", SIZE), Some(13.5));
        assert_eq!(read("13", Range { unit: "", ..SIZE }), Some(13.));
        assert_eq!(read("500", SIZE), Some(72.));
        assert_eq!(read("big", SIZE), None);
        assert_eq!(read("NaN", SIZE), None);
    }

    #[test]
    fn steps_stay_on_the_grid_and_in_the_range() {
        assert_eq!(stepped(0., 1., PART), 0.05);
        assert_eq!(stepped(-0.2, -1., PART), -0.2);
        assert_eq!(stepped(13.4, 1., SIZE), 14.);
        assert_eq!(stepped(70., 10., SIZE), 72.);
    }
}
