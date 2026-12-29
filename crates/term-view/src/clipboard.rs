//! Copy and paste.

use std::collections::VecDeque;
use std::time::Instant;

use dinorex_term::ScrollTo;
use dinorex_ui::Settings;
use gpui::{AppContext, ClipboardItem, Context, Keystroke, Task, Window};
use rex_client::{Input, Key, KeyAction};

use crate::actions::*;
use crate::keys;
use crate::paste;
use crate::prompt::Prompt;
use crate::view::{TerminalEvent, TerminalView};

impl TerminalView {
    pub(crate) fn copy(&mut self, _: &Copy, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_copying() && self.has_selection() {
            return self.yank(window, cx);
        }
        let text = self.terminal.selected_text();
        cx.spawn(async move |view, cx| {
            let Some(text) = text.await else {
                return;
            };
            let _ = view.update(cx, |view, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                view.flash_copy(cx);
            });
        })
        .detach();
    }

    /// The end of a selection with the mouse: a middle click pastes it anywhere, and the settings
    /// can put it in the clipboard too.
    pub(crate) fn copy_selected(&self, cx: &mut Context<Self>) {
        let text = self.terminal.selected_text();
        let to_clipboard = Settings::get(cx).copy_on_selection;
        cx.spawn(async move |view, cx| {
            let Some(text) = text.await else {
                return;
            };
            cx.update(|cx| cx.write_to_primary(ClipboardItem::new_string(text.clone())));
            if to_clipboard {
                cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text)));
                let _ = view.update(cx, |view, cx| view.flash_copy(cx));
            }
        })
        .detach();
    }

    /// Shows for a moment what was copied.
    fn flash_copy(&mut self, cx: &mut Context<Self>) {
        self.copied = Settings::get(cx).copy_animation.then(Instant::now);
        cx.notify();
    }

    pub(crate) fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_copy_mode(window, cx);
        let read = cx.read_from_clipboard_async();
        let read = cx.background_spawn(async move { read.await.ok().flatten() });
        self.paste_from(read, shortcut_key(window), cx);
    }

    pub(crate) fn paste_primary(&mut self, cx: &mut Context<Self>) {
        self.paste_from(cx.read_from_primary_async(), None, cx);
    }

    /// Pastes what was dropped here: text, files or an image.
    pub fn drop_item(&mut self, item: ClipboardItem, cx: &mut Context<Self>) {
        self.paste_from(Task::ready(Some(item)), None, cx);
    }

    /// Pastes when the other program has given its text. Without one the program gets `key`: it
    /// may know what to do with the clipboard.
    pub(crate) fn paste_from(
        &mut self,
        read: Task<Option<ClipboardItem>>,
        key: Option<Key>,
        cx: &mut Context<Self>,
    ) {
        self.end_sequence(cx);
        let text = cx.background_spawn(async move { paste::text(&read.await?) });
        self.steps.waiting.push_back(Step::Paste(text, key));
        self.go_on(cx);
    }

    /// Pastes a text that the app has. As for any other, the user is asked first when it could run
    /// something.
    pub(crate) fn paste_checked(&mut self, text: String, cx: &mut Context<Self>) {
        let text = Task::ready(Some(text));
        self.steps.waiting.push_back(Step::Paste(text, None));
        self.go_on(cx);
    }

    /// Sends an input after the pastes before it.
    pub(crate) fn send(&mut self, input: Input) {
        if self.steps.reading.is_some() || !self.steps.waiting.is_empty() {
            self.steps.waiting.push_back(Step::Input(input));
        } else {
            self.terminal.input(&input);
        }
    }

    /// Does the next steps, up to a paste that must be read or a question to the user.
    pub(crate) fn go_on(&mut self, cx: &mut Context<Self>) {
        while self.steps.reading.is_none()
            && self.question.is_none()
            && let Some(step) = self.steps.waiting.pop_front()
        {
            let (text, key) = match step {
                Step::Input(input) => {
                    self.terminal.input(&input);
                    continue;
                }
                Step::Paste(text, key) => (text, key),
            };
            self.steps.reading = Some(cx.spawn(async move |view, cx| {
                let text = text.await;
                let _ = view.update(cx, |view, cx| {
                    view.steps.reading = None;
                    if view.question.is_some() {
                        let again = Step::Paste(Task::ready(text), key);
                        view.steps.waiting.push_front(again);
                        return;
                    }
                    view.paste_text(text, key, cx);
                    view.go_on(cx);
                });
            }));
        }
    }

    fn paste_text(&mut self, text: Option<String>, key: Option<Key>, cx: &mut Context<Self>) {
        let Some(text) = text else {
            if let Some(key) = key {
                self.terminal.input(&Input::Key(key));
            }
            return;
        };
        if paste::is_risky(&text, self.frame.modes.bracketed_paste) {
            self.ask(Prompt::Paste(text), cx);
        } else {
            self.paste_now(text, cx);
        }
    }

    /// Nothing is asked any more.
    pub(crate) fn paste_now(&mut self, text: String, cx: &mut Context<Self>) {
        self.before_typing(cx);
        if self.rex.takes_paste(&text) {
            return self.terminal.input(&Input::Paste(text));
        }
        self.terminal.clear_selection();
        self.terminal.scroll(ScrollTo::Bottom);
        let sent = self.rex.paste_large(&self.session, &self.block, text);
        // What is typed waits until the server has all of it.
        self.steps.reading = Some(cx.spawn(async move |view, cx| {
            let sent = sent.await;
            let _ = view.update(cx, |view, cx| {
                view.steps.reading = None;
                match sent {
                    Err(error) if error.code() == Some("refused") => {
                        cx.emit(TerminalEvent::PasteTooLarge);
                    }
                    Err(error) => cx.emit(TerminalEvent::PasteFailed(error)),
                    Ok(()) => {}
                }
                view.go_on(cx);
            });
        }));
    }
}

/// What the user did since a paste that is not finished, in order.
#[derive(Default)]
pub struct Steps {
    waiting: VecDeque<Step>,
    reading: Option<Task<()>>,
}

enum Step {
    Input(Input),
    /// The text once it is read, and the key to send if there is none.
    Paste(Task<Option<String>>, Option<Key>),
}

/// The key of the shortcut that runs now, for the program. `None` from a menu.
fn shortcut_key(window: &Window) -> Option<Key> {
    let raw = gpui::raw_key()?;
    let modifiers = window.modifiers();
    let keystroke = Keystroke {
        modifiers,
        key: raw.unshifted.map(String::from).unwrap_or_default(),
        key_char: None,
    };
    let (capslock, action) = (window.capslock(), KeyAction::Press);
    Some(keys::key(
        raw,
        Some(&keystroke),
        modifiers,
        capslock,
        action,
    ))
}
