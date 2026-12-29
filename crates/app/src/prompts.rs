//! The questions that `init.lua` asks with `rex.ui`, for the window that will show them.
//!
//! Observe [`shared`], draw the last one of [`Prompts::open`], and call [`Prompts::answer`].
//! Another app can answer first: the question then leaves the list by itself.

use crate::core::Core;
use gpui::{App, AppContext, Context, Entity, Global, Task};
use rex_client::{Prompt, Update};
use serde_json::{Value, json};

pub struct Prompts {
    core: Entity<Core>,
    open: Vec<Prompt>,
}

#[allow(dead_code, reason = "the window of the questions comes later")]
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

#[allow(dead_code, reason = "the window of the questions comes later")]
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
                cx.notify();
            }
        })
        .detach();
        Self {
            core,
            open: Vec::new(),
        }
    }

    fn forget(&mut self, call_id: &str) {
        self.open.retain(|prompt| prompt.call_id != call_id);
    }
}

#[allow(dead_code, reason = "the window of the questions comes later")]
impl Prompts {
    /// The last one is the newest.
    pub fn open(&self) -> &[Prompt] {
        &self.open
    }

    /// When the server does not take the answer, the question stays open.
    pub fn answer(
        &self,
        call_id: &str,
        answer: Answer,
        cx: &mut Context<Self>,
    ) -> Task<rex_client::Result<()>> {
        let reply = self.core.read(cx).rex().answer(call_id, Ok(answer.value()));
        let call_id = call_id.to_owned();
        cx.spawn(async move |this, cx| {
            reply.await?;
            // It fails only when the app is closing.
            let _ = this.update(cx, |this, cx| {
                this.forget(&call_id);
                cx.notify();
            });
            Ok(())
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
