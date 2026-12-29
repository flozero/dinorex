//! Whether the chosen SSH agent answers, and how many keys it has.
//!
//! It is asked when the page opens, not again and again: some agents ask their user to unlock.

use crate::hosts::agent;
use dinorex_ui::controls::{button, card, setting_row};
use dinorex_ui::{PillKind, Settings};
use gpui::{AppContext, Context, IntoElement, ParentElement, Render, Task, Window};
use std::path::PathBuf;

#[derive(Default)]
pub struct AgentStatus {
    /// The socket of the last question. `None`: nothing was asked.
    asked: Option<Option<PathBuf>>,
    /// What it answered, or why it did not.
    answer: Option<Result<u32, String>>,
    asking: Option<Task<()>>,
}

impl AgentStatus {
    /// The settings have closed: the next time, it is asked again.
    pub fn closed(&mut self) {
        *self = Self::default();
    }

    fn ask(&mut self, cx: &mut Context<Self>) {
        let socket = agent::socket_to_ask(Settings::get(cx));
        self.asked = Some(socket.clone());
        self.answer = None;
        self.asking = socket.map(|socket| {
            let count = cx.background_spawn(async move {
                agent::count_keys(&socket).map_err(|error| crate::failure::sentence(error))
            });
            cx.spawn(async move |this, cx| {
                let answer = count.await;
                // It fails when the window has closed.
                let _ = this.update(cx, |this, cx| {
                    this.answer = Some(answer);
                    cx.notify();
                });
            })
        });
        cx.notify();
    }

    pub fn text(&self) -> String {
        match (&self.asked, &self.answer) {
            (Some(None), _) => "There is none: ssh uses the keys of its own files.".into(),
            (_, None) => "Asking…".into(),
            (_, Some(Ok(0))) => "It answers, and has no key.".into(),
            (_, Some(Ok(1))) => "It answers, and has 1 key.".into(),
            (_, Some(Ok(count))) => format!("It answers, and has {count} keys."),
            (_, Some(Err(why))) => format!("It does not answer. {why}"),
        }
    }
}

impl Render for AgentStatus {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.asked != Some(agent::socket_to_ask(Settings::get(cx))) {
            self.ask(cx);
        }
        let again = button("ask-agent", "Check Again", PillKind::Quiet)
            .on_click(cx.listener(|this, _, _, cx| this.ask(cx)));
        let row = setting_row("Status of the agent");
        card().child(row.about(self.text()).control(again))
    }
}
