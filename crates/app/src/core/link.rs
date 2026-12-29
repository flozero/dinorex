//! The connection as the user sees it: a short cut does not show.

use super::Core;
use dinorex_ui::Settings;
use gpui::Context;
use rex_client::{ConnectionState, State};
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
            // Trying again will not help.
            ConnectionState::Failed(_) => self.link = Link::Down,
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

/// The sessions that have just lost their last tab. The server keeps them, empty.
pub fn emptied(before: &State, now: &State) -> Vec<rex_client::SessionId> {
    let same_server = || {
        let instance = |state: &State| Some(state.server.as_ref()?.instance_id.clone());
        instance(before) == instance(now)
    };
    if !before.is_connected() || !now.is_connected() || !same_server() {
        return Vec::new();
    }
    let had_tabs = |id| {
        let session = before.session(id);
        session.is_some_and(|session| !session.windows.is_empty())
    };
    let sessions = now.sessions.iter();
    sessions
        .filter(|session| session.windows.is_empty() && had_tabs(&session.id))
        .map(|session| session.id.clone())
        .collect()
}
