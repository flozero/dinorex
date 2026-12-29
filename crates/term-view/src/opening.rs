//! What covers a terminal without its output: a quiet word while it opens, then an error with a
//! button to try again.

use dinorex_term::{Status, Terminal};
use dinorex_ui::{Settings, TextRole, Theme, Typography, working};
use gpui::{AnyElement, Context, IntoElement, Task, Window, div, prelude::*, px};

use crate::prompt::{button, card};
use crate::view::{TerminalView, cursor_defaults};

#[derive(Default)]
pub struct Opening {
    /// The last one we were told about.
    status: Status,
    /// The first screen came: it stays under what we say.
    has_screen: bool,
    wait: Wait,
    timer: Option<Task<()>>,
}

/// How long the output has been missing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Wait {
    /// Most terminals open in a blink: a word would only flash.
    #[default]
    Short,
    Long,
    TooLong,
}

#[derive(Debug, PartialEq)]
enum Cover {
    Nothing,
    Quiet,
    Error {
        title: &'static str,
        reason: Option<String>,
    },
}

impl Opening {
    fn is_waiting(&self) -> bool {
        matches!(self.status, Status::Opening | Status::Reconnecting)
    }

    fn cover(&self) -> Cover {
        if let Status::Ended(Some(reason)) = &self.status {
            return Cover::Error {
                title: "The terminal was disconnected",
                reason: Some(reason.clone()),
            };
        }
        if !self.is_waiting() {
            return Cover::Nothing;
        }
        let title = match (self.wait, self.has_screen) {
            (Wait::Long, false) => return Cover::Quiet,
            (Wait::Short | Wait::Long, _) => return Cover::Nothing,
            (Wait::TooLong, false) => "The terminal does not open",
            (Wait::TooLong, true) => "The terminal does not answer",
        };
        Cover::Error {
            title,
            reason: None,
        }
    }
}

impl TerminalView {
    /// Looks at the status of the last frame, which may not be drawn yet.
    pub(crate) fn watch_status(&mut self, cx: &mut Context<Self>) {
        let status = self.terminal.status();
        if self.opening.status == status {
            return;
        }
        let was_waiting = self.opening.is_waiting();
        self.opening.status = status;
        self.opening.has_screen |= matches!(self.opening.status, Status::Live | Status::Exited(_));
        if !self.opening.is_waiting() {
            self.opening.timer = None;
        } else if !was_waiting {
            self.wait_for_output(cx);
        }
    }

    /// Starts to count the time without output.
    pub(crate) fn wait_for_output(&mut self, cx: &mut Context<Self>) {
        self.opening.wait = Wait::Short;
        if !self.opening.is_waiting() {
            return;
        }
        let settings = Settings::get(cx);
        let (grace, limit) = (
            settings.terminal_opening_grace,
            settings.terminal_opening_limit,
        );
        self.opening.timer = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(grace).await;
            let mut waiting = view.update(cx, |view, cx| {
                view.opening.wait = Wait::Long;
                cx.notify();
            });
            while waiting.is_ok() {
                cx.background_executor().timer(limit).await;
                waiting = view.update(cx, |view, cx| {
                    // Without a server the app says it, and the terminal can only wait.
                    if view.rex.state().is_connected() {
                        view.opening.wait = Wait::TooLong;
                        cx.notify();
                    }
                });
            }
        }));
    }

    /// Opens the stream again. The server sends the whole screen.
    pub(crate) fn retry(&mut self, cx: &mut Context<Self>) {
        let defaults = cursor_defaults(cx);
        match Terminal::open(&self.rex, &self.session, &self.block, defaults) {
            Ok(terminal) => {
                self.opening = Opening::default();
                self.set_terminal(terminal, cx);
            }
            Err(error) => log::debug!("could not open the terminal again: {error}"),
        }
    }

    pub(crate) fn has_failed(&self) -> bool {
        matches!(self.opening.cover(), Cover::Error { .. }) && !self.cannot_open()
    }

    /// The block is gone and the pane goes with it, or the server says why it does not run and
    /// the pane shows that.
    fn cannot_open(&self) -> bool {
        let state = self.rex.state();
        let session = state.session_of(&self.block);
        let block = session.and_then(|session| session.block(&self.block));
        state.is_connected() && block.is_none_or(|block| block.availability.is_some())
    }

    pub(crate) fn render_opening(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let theme = Theme::get(cx);
        let content = match self.opening.cover() {
            Cover::Nothing => return None,
            _ if self.cannot_open() => return None,
            Cover::Quiet => {
                let color = theme.palette.content_secondary;
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .text_role(TextRole::Row)
                    .text_color(color)
                    .child(working("opening", None, color))
                    .child("Opening…")
                    .into_any_element()
            }
            Cover::Error { title, reason } => {
                let retry = button("retry", "Retry", theme.surfaces.text)
                    .on_click(cx.listener(|view, _, _, cx| view.retry(cx)));
                let reason = reason.map(Into::into).into_iter().collect();
                card(title, reason, vec![retry], window, cx).into_any_element()
            }
        };
        let layer = div()
            .absolute()
            .inset_0()
            .p(px(12.0))
            .flex()
            .items_center()
            .justify_center()
            .child(content);
        Some(layer.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cover(status: Status, wait: Wait) -> Cover {
        let opening = Opening {
            has_screen: status != Status::Opening,
            status,
            wait,
            timer: None,
        };
        opening.cover()
    }

    #[test]
    fn a_terminal_that_opens_fast_shows_no_word() {
        assert_eq!(cover(Status::Opening, Wait::Short), Cover::Nothing);
        assert_eq!(cover(Status::Opening, Wait::Long), Cover::Quiet);
        assert_eq!(cover(Status::Live, Wait::TooLong), Cover::Nothing);
    }

    #[test]
    fn a_terminal_that_never_opened_says_that_it_still_tries() {
        let opening = Opening {
            status: Status::Reconnecting,
            wait: Wait::Long,
            ..Opening::default()
        };
        assert_eq!(opening.cover(), Cover::Quiet);
    }

    #[test]
    fn only_a_failure_is_an_error() {
        let is_error = |status, wait| matches!(cover(status, wait), Cover::Error { .. });
        assert!(is_error(Status::Opening, Wait::TooLong));
        assert!(is_error(Status::Reconnecting, Wait::TooLong));
        assert!(is_error(Status::Ended(Some("why".into())), Wait::Short));
        // The app covers these ones, and the last screen stays.
        assert!(!is_error(Status::Reconnecting, Wait::Long));
        assert!(!is_error(Status::Ended(None), Wait::TooLong));
        assert!(!is_error(Status::Exited(1), Wait::TooLong));
    }
}
