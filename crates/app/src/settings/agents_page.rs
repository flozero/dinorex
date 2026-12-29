//! The page Integrations: Rex for the coding agents of this computer.

use super::screen::{Question, Screen};
use crate::agents::{self, Change};
use dinorex_ui::controls::{card, card_section, setting_row};
use gpui::{AnyElement, Context, IntoElement, ParentElement};
use std::rc::Rc;

impl Screen {
    pub(super) fn agents(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let screen = cx.weak_entity();
        let ask: agents::AskToRemove = Rc::new(move |id, window, cx| {
            let (title, text) = agents::removal(id, cx);
            let id = id.to_owned();
            let question = Question {
                title: title.into(),
                text: text.into(),
                button: "Remove".into(),
                act: Rc::new(move |_, cx| agents::change(Change::Remove, vec![id.clone()], cx)),
            };
            // It fails when the window has closed.
            let _ = screen.update(cx, |screen, cx| screen.ask(question, window, cx));
        });
        let about = setting_row("Teach your agents to use Rex")
            .about("A skill with the rex command, and a hook that says where they run. A copy of each file is made before it changes.");
        let list = card().child(about).children(agents::list(Some(ask), cx));
        let list = card_section("Coding agents", list).into_any_element();
        let names = agents::names_row(cx)
            .map(|row| card_section("Behavior", card().child(row)).into_any_element());
        [Some(list), names].into_iter().flatten().collect()
    }
}
