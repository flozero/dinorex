//! Copy and paste.

use std::time::Instant;

use gpui::{ClipboardItem, Context, Window};
use rex_client::Input;

use crate::actions::*;
use crate::paste::{self, Pasted};
use crate::prompt::Prompt;
use crate::view::{TerminalEvent, TerminalView};

/// The server does not take a larger one as an input.
const LARGEST: usize = 1_000_000;

impl TerminalView {
    pub(crate) fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        let text = self.terminal.selected_text();
        cx.spawn(async move |view, cx| {
            let Some(text) = text.await else {
                return;
            };
            let _ = view.update(cx, |view, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                view.copied = Some(Instant::now());
                cx.notify();
            });
        })
        .detach();
    }

    /// The end of a selection with the mouse: a middle click pastes it anywhere.
    pub(crate) fn copy_to_primary(&self, cx: &mut Context<Self>) {
        let text = self.terminal.selected_text();
        cx.spawn(async move |_, cx| {
            if let Some(text) = text.await {
                cx.update(|cx| cx.write_to_primary(ClipboardItem::new_string(text)));
            }
        })
        .detach();
    }

    pub(crate) fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        let used = cx
            .read_from_clipboard()
            .is_some_and(|item| self.paste_item(&item, cx));
        if !used {
            // The key goes to the program: it may know what to do with the clipboard.
            cx.propagate();
        }
    }

    pub(crate) fn paste_primary(&mut self, cx: &mut Context<Self>) {
        if let Some(item) = cx.read_from_primary() {
            self.paste_item(&item, cx);
        }
    }

    fn paste_item(&mut self, item: &ClipboardItem, cx: &mut Context<Self>) -> bool {
        let text = match paste::read(item) {
            Some(Pasted::Text(text)) => text,
            Some(Pasted::Image(image)) => match paste::save_image(image) {
                Ok(path) => paste::quote(&path),
                Err(error) => {
                    log::warn!("the pasted image was not saved: {error}");
                    return false;
                }
            },
            None => return false,
        };
        if text.len() > LARGEST {
            cx.emit(TerminalEvent::PasteTooLarge);
        } else if paste::is_risky(&text, self.frame.modes.bracketed_paste) {
            self.prompt = Some(Prompt::Paste(text));
            cx.notify();
        } else {
            self.type_input(Input::Paste(text), cx);
        }
        true
    }
}
