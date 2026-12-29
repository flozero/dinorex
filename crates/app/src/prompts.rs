//! The questions that `init.lua` asks with `rex.ui`, for the window that will show them.
//!
//! `palette/questions.rs` draws them. Another app can answer first: the question then leaves the
//! list by itself.

use crate::core::Core;
use gpui::{App, AppContext, Context, Entity, Global, Task};
use rex_client::{Prompt, Update};
use serde_json::{Value, json};

pub struct Prompts {
    core: Entity<Core>,
    open: Vec<Prompt>,
    /// The ones that a window shows, or has shown, by the id of their call.
    shown: Vec<String>,
    /// The ones whose answer is on its way.
    answered: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// To a field.
    Text(String),
    /// To a list: the ids of the items.
    Chosen(Vec<String>),
    Cancelled,
}

struct Shared(Entity<Prompts>);

impl Global for Shared {}

pub fn shared(cx: &App) -> &Entity<Prompts> {
    &cx.global::<Shared>().0
}

pub fn start(core: &Entity<Core>, cx: &mut App) {
    let prompts = cx.new(|cx| Prompts::new(core.clone(), cx));
    cx.set_global(Shared(prompts));
}

impl Prompts {
    fn new(core: Entity<Core>, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&core, |this, _, update: &Update, cx| {
            match update {
                Update::Prompt(prompt) => this.open.push(prompt.clone()),
                Update::PromptEnded { call_id, .. } => this.forget(call_id),
                _ => return,
            }
            cx.notify();
        })
        .detach();
        // The server forgets its questions with the connection.
        cx.observe(&core, |this, core, cx| {
            if !this.open.is_empty() && !core.read(cx).state().is_connected() {
                this.open.clear();
                this.shown.clear();
                this.answered.clear();
                cx.notify();
            }
        })
        .detach();
        Self {
            core,
            open: Vec::new(),
            shown: Vec::new(),
            answered: Vec::new(),
        }
    }

    fn forget(&mut self, call_id: &str) {
        self.open.retain(|prompt| prompt.call_id != call_id);
        self.shown.retain(|other| other != call_id);
        self.answered.retain(|other| other != call_id);
    }

    /// The last one is the newest.
    pub fn open(&self) -> &[Prompt] {
        &self.open
    }

    /// Whether this question still waits for the user.
    pub fn is_waiting(&self, call_id: &str) -> bool {
        let is_open = self.open.iter().any(|prompt| prompt.call_id == call_id);
        is_open && !self.answered.iter().any(|answered| answered == call_id)
    }

    /// The questions that no window has shown. From now on they are shown.
    pub fn take_new(&mut self) -> Vec<Prompt> {
        let open = self.open.iter();
        let new = open.filter(|prompt| !self.shown.contains(&prompt.call_id));
        let new: Vec<_> = new.cloned().collect();
        self.shown
            .extend(new.iter().map(|prompt| prompt.call_id.clone()));
        new
    }

    /// The window that showed these has closed: another one can.
    pub fn give_back(&mut self, call_ids: &[String], cx: &mut Context<Self>) {
        self.shown.retain(|shown| !call_ids.contains(shown));
        cx.notify();
    }

    /// When the server does not take the answer, the question stays open. Until it says so, there
    /// is no second answer.
    pub fn answer(
        &mut self,
        call_id: &str,
        answer: Answer,
        cx: &mut Context<Self>,
    ) -> Task<rex_client::Result<()>> {
        if !self.is_waiting(call_id) {
            return Task::ready(Ok(()));
        }
        self.answered.push(call_id.to_owned());
        let reply = self.core.read(cx).rex().answer(call_id, Ok(answer.value()));
        let call_id = call_id.to_owned();
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            // It fails only when the app is closing.
            let _ = this.update(cx, |this, cx| {
                match reply {
                    Ok(()) => this.forget(&call_id),
                    Err(_) => this.answered.retain(|other| *other != call_id),
                }
                cx.notify();
            });
            reply
        })
    }
}

impl Answer {
    fn value(self) -> Value {
        match self {
            Self::Text(text) => json!({"text": text}),
            Self::Chosen(ids) => json!({"ids": ids}),
            Self::Cancelled => json!({"cancelled": true}),
        }
    }
}
