//! Keys, dead keys and input methods.

use std::ops::Range;
use std::time::Instant;

use gpui::{
    Bounds, Context, EntityInputHandler, KeyDownEvent, KeyUpEvent, Keystroke,
    ModifiersChangedEvent, Pixels, UTF16Selection, Window,
};
use rex_client::{Input, KeyAction};

use crate::keys;
use crate::view::TerminalView;

impl TerminalView {
    /// A key that no shortcut took. It never goes further: the window would type its text again.
    pub(crate) fn key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        if self.question.is_some() {
            self.prompt_key(event, cx);
            self.last_key = Some(Instant::now());
            return;
        }
        self.last_key = Some(Instant::now());
        if self.is_copying() {
            return self.copy_mode_key(&event.keystroke, window, cx);
        }
        if self.has_failed() && event.keystroke.key == "enter" {
            return self.retry(cx);
        }
        let action = if event.is_held {
            KeyAction::Repeat
        } else {
            KeyAction::Press
        };
        let keystroke = &event.keystroke;
        let input = match (gpui::raw_key(), &keystroke.key_char) {
            (Some(raw), _) => {
                if !event.is_held {
                    self.pressed_keys.push(raw.code);
                }
                let (modifiers, capslock) = (window.modifiers(), window.capslock());
                Input::Key(keys::key(raw, Some(keystroke), modifiers, capslock, action))
            }
            // From an input method.
            (None, Some(text)) => Input::Text(text.clone()),
            (None, None) => return,
        };
        self.type_input(input, cx);
    }

    /// Sends what the user types.
    pub(crate) fn type_input(&mut self, input: Input, cx: &mut Context<Self>) {
        self.before_typing(cx);
        self.send(input);
    }

    pub(crate) fn before_typing(&mut self, cx: &mut Context<Self>) {
        self.claim_if_lost(cx);
        self.show_live();
        self.glide.stop();
        self.blink.restart(cx);
    }

    /// Some programs ask for releases too: the server knows which ones. They only hear of the
    /// keys that they saw go down, not of the ones of shortcuts.
    pub(crate) fn key_up(
        &mut self,
        event: &KeyUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        let Some(raw) = gpui::raw_key() else {
            return;
        };
        let count = self.pressed_keys.len();
        self.pressed_keys.retain(|code| *code != raw.code);
        if self.pressed_keys.len() < count {
            let (modifiers, capslock) = (window.modifiers(), window.capslock());
            let keystroke = Some(&event.keystroke);
            let key = keys::key(raw, keystroke, modifiers, capslock, KeyAction::Release);
            self.send(Input::Key(key));
        }
    }

    pub(crate) fn modifiers_changed(
        &mut self,
        event: &ModifiersChangedEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.link_key_changed(event.modifiers, window, cx);
        let raw = gpui::raw_key().filter(|raw| keys::is_modifier(*raw));
        if let Some(raw) = raw
            && self.question.is_none()
            // The program may have seen it go down before copy mode.
            && !(raw.pressed && self.is_copying())
        {
            let action = if raw.pressed {
                KeyAction::Press
            } else {
                KeyAction::Release
            };
            let key = keys::key(raw, None, event.modifiers, event.capslock, action);
            self.send(Input::Key(key));
        }
    }
}

/// The text of a terminal is not one that input methods can edit: they only see what they write.
impl EntityInputHandler for TerminalView {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let end = utf16_len(&self.preedit);
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        (!self.preedit.is_empty()).then(|| 0..utf16_len(&self.preedit))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.preedit.clear();
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.preedit.clear();
        if self.is_copying() {
            // A sign that takes two keys on this layout.
            for character in text.chars() {
                let keystroke = Keystroke {
                    key_char: Some(character.to_string()),
                    ..Default::default()
                };
                self.copy_mode_key(&keystroke, window, cx);
            }
            return cx.notify();
        }
        if !text.is_empty() && self.question.is_none() {
            self.type_input(Input::Text(text.to_string()), cx);
        }
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        new_text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.preedit = new_text.to_string();
        cx.notify();
    }

    /// The list of an input method opens under the cursor.
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (grid, cursor) = (self.grid.as_ref()?, self.frame.cursor?);
        let columns = cursor.column..cursor.column + 1;
        Some(grid.cells(&columns, cursor.row.into()))
    }

    fn character_index_for_point(
        &mut self,
        _: gpui::Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}
