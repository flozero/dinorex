//! The rhythm of cursors and text that blink. No timer runs when nothing does.

use std::time::Duration;

use gpui::{Context, Task};

use crate::view::TerminalView;

#[derive(Default)]
pub struct Blink {
    hidden: bool,
    /// How long the cursor is shown, then hidden.
    half: Duration,
    timer: Option<Task<()>>,
}

impl Blink {
    pub fn is_on(&self) -> bool {
        !self.hidden
    }

    /// Starts or stops with what is on screen. `half` is `None` when nothing blinks.
    pub fn set_needed(&mut self, half: Option<Duration>, cx: &mut Context<TerminalView>) {
        let Some(half) = half else {
            *self = Self::default();
            return;
        };
        if self.timer.is_none() || self.half != half {
            self.half = half;
            self.start(cx);
        }
    }

    /// Shows the cursor again, for a whole beat.
    pub fn restart(&mut self, cx: &mut Context<TerminalView>) {
        if self.timer.is_some() {
            self.start(cx);
        }
    }

    fn start(&mut self, cx: &mut Context<TerminalView>) {
        self.hidden = false;
        let half = self.half;
        self.timer = Some(cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(half).await;
                let alive = view.update(cx, |view, cx| {
                    view.blink.hidden = !view.blink.hidden;
                    cx.notify();
                });
                if alive.is_err() {
                    return;
                }
            }
        }));
    }
}
