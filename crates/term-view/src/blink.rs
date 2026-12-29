//! The rhythm of cursors and text that blink. No timer runs when nothing does.

use std::time::Duration;

use gpui::{Context, Task};

use crate::view::TerminalView;

const HALF: Duration = Duration::from_millis(600);

#[derive(Default)]
pub struct Blink {
    hidden: bool,
    timer: Option<Task<()>>,
}

impl Blink {
    pub fn is_on(&self) -> bool {
        !self.hidden
    }

    /// Starts or stops with what is on screen.
    pub fn set_needed(&mut self, needed: bool, cx: &mut Context<TerminalView>) {
        if !needed {
            *self = Self::default();
        } else if self.timer.is_none() {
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
        self.timer = Some(cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(HALF).await;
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
