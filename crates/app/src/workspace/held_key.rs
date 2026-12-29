//! A key held down goes on where it was pressed. The focus can go somewhere else meanwhile: its
//! repeats must not write in a field that has just opened, nor answer a question.

use super::Workspace;
use gpui::{Context, FocusHandle, KeyDownEvent, KeyUpEvent, Window};

/// The key pressed last, until it goes up.
pub struct HeldKey {
    /// Its evdev code.
    code: Option<u32>,
    /// `None`: a shortcut took it, and decides about the repeats.
    receiver: Option<Receiver>,
}

/// What had the focus.
type Receiver = Option<FocusHandle>;

impl HeldKey {
    fn goes_on(&self, focused: &Receiver) -> bool {
        self.code == code()
            && self
                .receiver
                .as_ref()
                .is_none_or(|before| before == focused)
    }
}

fn code() -> Option<u32> {
    gpui::raw_key().map(|raw| raw.code)
}

impl Workspace {
    pub fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.forget_tab_keys(cx);
        let focused = window.focused(cx);
        // A field can have taken the press before the window saw it.
        let goes_on = |held: &HeldKey| held.goes_on(&focused);
        if event.is_held && !self.held_key.as_ref().is_some_and(goes_on) {
            return cx.stop_propagation();
        }
        let is_shortcut = self.press_key(event, window, cx);
        if is_shortcut {
            cx.stop_propagation();
        }
        if !event.is_held {
            self.held_key = Some(HeldKey {
                code: code(),
                receiver: (!is_shortcut).then_some(focused),
            });
        }
    }

    /// For a page that opens in the field that already has the focus.
    pub(crate) fn forget_held_key(&mut self) {
        self.held_key = None;
    }

    pub fn key_up(&mut self, _: &KeyUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.held_key.take_if(|held| held.code == code());
    }
}
