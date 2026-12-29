//! A text to type, that counts once the user has finished.

use super::text_box;
use gpui::{
    AppContext, Context, Entity, EventEmitter, IntoElement, Pixels, Render, SharedString,
    Subscription, Window,
};
use gpui_base::input::{InputEvent, InputState};

/// The user chose this text, without the spaces around it.
pub struct TextChanged(pub SharedString);

/// What is typed counts after Enter, or when the focus leaves.
pub struct TextLine {
    value: SharedString,
    width: Pixels,
    text: Entity<InputState>,
    _events: Subscription,
}

impl EventEmitter<TextChanged> for TextLine {}

impl TextLine {
    pub fn new(
        value: impl Into<SharedString>,
        placeholder: impl Into<SharedString>,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (value, placeholder) = (value.into(), placeholder.into());
        let text = cx.new(|cx| {
            let text = InputState::new(window, cx).placeholder(placeholder);
            text.default_value(value.clone())
        });
        let events = cx.subscribe(&text, |this, _, event, cx| match event {
            InputEvent::PressEnter { .. } | InputEvent::Blur => this.commit(cx),
            _ => {}
        });
        Self {
            value,
            width,
            text,
            _events: events,
        }
    }

    /// Shows a text that changed somewhere else.
    pub fn set_value(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.value != value {
            self.value = value.to_owned().into();
            let value = self.value.clone();
            self.text
                .update(cx, |state, cx| state.set_value(value, window, cx));
            cx.notify();
        }
    }

    pub fn input(&self) -> &Entity<InputState> {
        &self.text
    }

    fn commit(&mut self, cx: &mut Context<Self>) {
        let typed = self.text.read(cx).value().trim().to_owned();
        if self.value != typed {
            self.value = typed.into();
            cx.emit(TextChanged(self.value.clone()));
        }
    }
}

impl Render for TextLine {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        text_box(&self.text, self.width, window, cx)
    }
}
