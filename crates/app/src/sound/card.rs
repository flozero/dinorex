//! The question before the microphone opens.
//!
//! Only a click or a new key in this card is a yes: never a script, a key that was down before, or
//! what the user was still typing.

use super::Kind;
use crate::calm::Calm;
use crate::workspace::Workspace;
use dinorex_ui::{Elevation, Icon, PillKind, TextRole, Theme, Typography, pill_button, popup};
use gpui::{
    Context, Entity, FocusHandle, KeyDownEvent, Pixels, SharedString, Window, div, prelude::*, px,
};
use rex_client::{SessionId, UserAgreed};

const WIDTH: Pixels = px(300.);

pub struct MicrophoneCard {
    workspace: Entity<Workspace>,
    session: SessionId,
    name: SharedString,
    host: SharedString,
    focus: FocusHandle,
    calm: Calm,
    /// From 0 to 1 while it opens, set by the window.
    pub shown: f32,
}

impl MicrophoneCard {
    pub fn new(
        workspace: Entity<Workspace>,
        session: SessionId,
        name: String,
        host: SharedString,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            workspace,
            session,
            name: name.replace(char::is_control, " ").into(),
            host,
            focus: cx.focus_handle(),
            calm: Calm::default(),
            shown: 0.,
        }
    }

    /// The keys typed before the user can see the question are for the terminal.
    fn take_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.calm.begin();
        self.focus.focus(window, cx);
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let was_calm = self.calm.key();
        cx.stop_propagation();
        match event.keystroke.key.as_str() {
            "escape" => self.cancel(window, cx),
            "enter" if was_calm && !event.is_held => self.agree(window, cx),
            _ => {}
        }
    }

    fn cancel(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.workspace
            .update(cx, |workspace, cx| workspace.close_popup(window, cx));
    }

    fn agree(&self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.session.clone();
        self.workspace.update(cx, |workspace, cx| {
            workspace.close_popup(window, cx);
            workspace.open_sound(Kind::Microphone(UserAgreed), session, cx);
        });
    }
}

impl Render for MicrophoneCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.shown >= 1. && !self.calm.has_begun() {
            cx.defer_in(window, Self::take_keyboard);
        }
        let theme = Theme::get(cx);
        let (danger, secondary) = (theme.palette.danger, theme.surfaces.text_secondary);
        let text = |role, text: SharedString| div().max_w_full().text_role(role).child(text);
        let cancel = pill_button("cancel", "Cancel", PillKind::Quiet, cx)
            .flex_1()
            .on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx)));
        let open = pill_button("open", "Open Microphone", PillKind::Danger, cx)
            .flex_1()
            .on_click(cx.listener(|this, _, window, cx| {
                // A click meant for what was there before.
                if this.calm.is_calm() {
                    this.agree(window, cx);
                }
            }));
        let card = popup(Elevation::Popup, window, cx)
            .id("microphone-card")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .occlude()
            .w(WIDTH)
            .p(px(14.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .text_center()
            .child(Icon::Microphone.view(px(22.)).text_color(danger))
            .child(text(TextRole::CardTitle, "Open your microphone?".into()))
            .child(
                text(
                    TextRole::CardText,
                    format!(
                        "Programs of the session “{}” on {} can hear you until you close it.",
                        self.name, self.host
                    )
                    .into(),
                )
                .text_color(secondary),
            )
            .child(
                div()
                    .flex()
                    .w_full()
                    .mt(px(8.))
                    .gap(px(6.))
                    .child(cancel)
                    .child(open),
            );
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .opacity(self.shown)
            .child(card)
    }
}
