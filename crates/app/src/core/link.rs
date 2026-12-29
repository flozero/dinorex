//! The connection as the user sees it: a short cut does not show.

use super::Core;
use dinorex_ui::Settings;
use gpui::Context;
use rex_client::ConnectionState;
use std::time::Instant;

/// How the connection is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Link {
    #[default]
    Up,
    /// It was cut at that moment, too short a time ago to say it.
    Cut(Instant),
    /// It is time to say it.
    Down,
}

impl Core {
    /// Whether to show that there is no connection.
    pub fn is_down(&self) -> bool {
        self.link == Link::Down
    }

    pub(super) fn follow_link(&mut self, cx: &mut Context<Self>) {
        match &self.state.connection {
            ConnectionState::Connected => self.link = Link::Up,
            // Nothing will try again.
            ConnectionState::Failed(_) | ConnectionState::Closed => self.link = Link::Down,
            _ if self.link == Link::Up => self.cut(cx),
            _ => {}
        }
    }

    pub(super) fn cut(&mut self, cx: &mut Context<Self>) {
        let cut = Link::Cut(Instant::now());
        self.link = cut;
        let grace = cx
            .background_executor()
            .timer(Settings::get(cx).connection_grace);
        cx.spawn(async move |core, cx| {
            grace.await;
            // It fails only when the app is closing.
            let _ = core.update(cx, |core, cx| {
                // Another one may have come since.
                if core.link == cut {
                    core.link = Link::Down;
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
