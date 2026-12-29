//! How other devices reach the server of this computer: through Tailscale, or once paired. The
//! server does all of it. It only listens to its own socket for this, so the page is about this
//! computer, whatever host the window shows.
//!
//! No event says how a pairing goes, so the page asks again while it is on screen.

mod pairing;
mod tailscale;

use super::screen::{Question, Screen};
use crate::core::Core;
use crate::failure;
use gpui::{
    App, Context, Entity, Focusable, IntoElement, ParentElement, Render, SharedString, Styled,
    Task, WeakEntity, Window, div, px,
};
use gpui_base::input::InputState;
use pairing::{Pairing, PairingSheet};
use serde::Deserialize;
use serde_json::{Value, json};
use std::rc::Rc;
use std::time::Duration;
use tailscale::{SignIn, Tailscale};

/// Between two questions to the server.
const PAUSE: Duration = Duration::from_secs(1);

/// What the server says. It leaves out what it cannot do.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Status {
    tailscale: Option<Tailscale>,
    pairing: Option<Pairing>,
}

pub struct Access {
    screen: WeakEntity<Screen>,
    core: Entity<Core>,
    status: Status,
    /// Asks the server until the page is not drawn any more.
    following: Option<Task<()>>,
    is_drawn: bool,
    /// The field with the name of this computer on the tailnet.
    hostname: Option<Entity<InputState>>,
    sign_in: Option<SignIn>,
    sheet: Option<PairingSheet>,
}

impl Access {
    pub fn new(screen: WeakEntity<Screen>, core: Entity<Core>, cx: &mut Context<Self>) -> Self {
        cx.observe(&core, |_, _, cx| cx.notify()).detach();
        Self {
            screen,
            core,
            status: Status::default(),
            following: None,
            is_drawn: false,
            hostname: None,
            sign_in: None,
            sheet: None,
        }
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        self.is_drawn = true;
        if self.following.is_some() {
            return;
        }
        self.following = Some(cx.spawn(async move |this, cx| {
            loop {
                let status = this.update(cx, |this, cx| {
                    let rex = this.core.read(cx).rex().clone();
                    rex.call("server.status", json!({}))
                });
                // The window has closed.
                let Ok(status) = status else { return };
                let status = status.await.ok();
                let status = status.and_then(|status| serde_json::from_value(status).ok());
                let goes_on = this.update(cx, |this, cx| {
                    this.take(status.unwrap_or_default(), cx);
                    this.is_drawn = false;
                    // Drawing says that the page is still there.
                    cx.notify();
                });
                if goes_on.is_err() {
                    return;
                }
                cx.background_executor().timer(PAUSE).await;
                let goes_on = this.update(cx, |this, _| {
                    if !this.is_drawn {
                        this.following = None;
                    }
                    this.is_drawn
                });
                if !goes_on.unwrap_or(false) {
                    return;
                }
            }
        }));
    }

    fn take(&mut self, status: Status, cx: &mut Context<Self>) {
        self.status = status;
        self.follow_request();
        cx.notify();
    }

    /// Asks the server to change something. Its answer has the new status.
    fn call(&mut self, method: &str, args: Value, cx: &mut Context<Self>) {
        let reply = self.core.read(cx).rex().call(method, args);
        cx.spawn(async move |this, cx| {
            let answer = reply.await;
            // It fails when the window has closed.
            let _ = this.update(cx, |this, cx| match answer {
                Ok(answer) => {
                    let changed: Status = serde_json::from_value(answer).unwrap_or_default();
                    let now = this.status.clone();
                    let status = Status {
                        tailscale: changed.tailscale.or(now.tailscale),
                        pairing: changed.pairing.or(now.pairing),
                    };
                    this.take(status, cx);
                }
                Err(error) => failure::tell(&error, cx),
            });
        })
        .detach();
    }

    fn ask(
        &self,
        title: impl Into<SharedString>,
        text: &'static str,
        button: &'static str,
        act: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.weak_entity();
        let question = Question {
            title: title.into(),
            text: text.into(),
            button: button.into(),
            act: Rc::new(move |_, cx| {
                // It fails when the window has closed.
                let _ = this.update(cx, |this, cx| act(this, cx));
            }),
        };
        let _ = self
            .screen
            .update(cx, |screen, cx| screen.ask(question, window, cx));
    }

    /// What is over the whole panel.
    pub fn over(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if let Some(sheet) = self.pairing_sheet(cx) {
            return Some(sheet);
        }
        self.sign_in_sheet(window, cx)
    }

    /// The settings have closed.
    pub fn closed(&mut self, cx: &mut Context<Self>) {
        self.sign_in = None;
        self.stop_pairing(cx);
    }

    fn give_focus_back(&self, window: &mut Window, cx: &mut App) {
        let _ = self
            .screen
            .update(cx, |screen, cx| screen.focus_handle(cx).focus(window, cx));
    }
}

impl Render for Access {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow(cx);
        let core = self.core.read(cx);
        let can_change = core.is_same_computer() && core.state().is_connected();
        let cards = can_change.then(|| [self.tailscale_card(window, cx), self.pairing_card(cx)]);
        div()
            .flex()
            .flex_col()
            .gap(px(22.))
            .children(cards.into_iter().flatten().flatten())
    }
}
