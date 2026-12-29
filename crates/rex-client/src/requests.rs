//! What the app and the server ask each other: actions, keys for scripts, and questions to the
//! user.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::sync::oneshot;

use crate::calls::parse;
use crate::ids::*;
use crate::input::Key;
use crate::outbox::Op;
use crate::rex::{Reply, Rex};
use crate::shared::Shared;
use crate::view::or_default;
use crate::{Error, Result};

/// An action can wait for the user, for as long as its prompt is open.
const ACTION_TIMEOUT: Duration = Duration::from_secs(60 * 60);

type Args = Map<String, Value>;

/// Someone, such as `rex do`, asks the app to perform one of its actions.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Perform {
    pub call_id: String,
    pub action: String,
    #[serde(default, deserialize_with = "or_default")]
    pub args: Args,
    #[serde(default, deserialize_with = "or_default")]
    pub origin: String,
    #[serde(rename = "session_id")]
    pub session: Option<SessionId>,
    #[serde(rename = "block_id")]
    pub block: Option<BlockId>,
    #[serde(default, deserialize_with = "or_default")]
    pub requester: Asker,
}

/// Who asks.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Asker {
    /// What it says about itself, for people.
    #[serde(default, deserialize_with = "or_default")]
    pub info: AskerInfo,
    /// What the server knows about it: the only part to trust.
    #[serde(default, deserialize_with = "or_default")]
    pub principal: Principal,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct AskerInfo {
    pub name: Option<String>,
    pub kind: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Principal {
    /// `peer` for a program of this computer.
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub transport: String,
}

/// An action of the configuration file asks the user something. Several apps can show it: the
/// first answer counts.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Prompt {
    pub call_id: String,
    /// The name of the action that asks.
    pub action: Option<String>,
    #[serde(rename = "prompt")]
    pub kind: PromptKind,
    /// How long the server waits for the answer.
    pub timeout_ms: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PromptKind {
    /// Asks for a line of text.
    Input {
        title: String,
        placeholder: Option<String>,
        /// What the field has at first.
        value: Option<String>,
        /// The label of the button.
        confirm: Option<String>,
    },
    /// Asks to choose in a list.
    Pick {
        title: String,
        placeholder: Option<String>,
        /// What the field has at first.
        value: Option<String>,
        confirm: Option<String>,
        #[serde(default, deserialize_with = "or_default")]
        multiple: bool,
        /// A text that is not in the list is an answer too.
        #[serde(default, deserialize_with = "or_default")]
        allow_other: bool,
        #[serde(default, deserialize_with = "or_default")]
        items: Vec<PromptItem>,
    },
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PromptItem {
    pub id: String,
    #[serde(default, deserialize_with = "or_default")]
    pub title: String,
    pub subtitle: Option<String>,
    pub icon: Option<String>,
    pub detail: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub selected: bool,
}

/// Why the app does not do what it was asked. The code is one that the protocol knows:
/// `not_supported`, `refused` or `internal`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Refusal {
    pub code: &'static str,
    pub message: String,
}

impl Refusal {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        let message = message.into();
        Self { code, message }
    }
}

/// What made an action run. Scripts can read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Key,
    Palette,
    Api,
}

/// What an action of the server gives back.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct ActionResult {
    #[serde(default)]
    pub result: Value,
    /// What the app must do now, in this order.
    #[serde(default, deserialize_with = "or_default")]
    pub client_actions: Vec<ClientAction>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ClientAction {
    pub action: String,
    #[serde(default, deserialize_with = "or_default")]
    pub args: Args,
}

impl Rex {
    /// Runs an action of the configuration file or of a block, after the keys typed before.
    pub fn run_action(
        &self,
        action: &str,
        args: &Args,
        origin: Origin,
        place: Option<(&SessionId, &BlockId)>,
    ) -> Reply<ActionResult> {
        const METHOD: &str = "client.action";
        let mut payload = json!({"action": action, "origin": origin});
        // The actions of a block refuse even an empty list.
        if !args.is_empty() {
            payload["args"] = args.clone().into();
        }
        if let Some((session, block)) = place {
            payload["session_id"] = json!(session);
            payload["block_id"] = json!(block);
        }
        let answer = self.ask_in_order(METHOD, payload, ACTION_TIMEOUT);
        self.spawn(async move { parse(METHOD, answer.await?) })
    }

    /// Sends a key that a function of the configuration file is bound to. The block gets it when
    /// the function does not want it. `prefix` has the keys before it, in a sequence.
    pub fn send_key(
        &self,
        session: &SessionId,
        block: Option<&BlockId>,
        key: &Key,
        prefix: &[String],
    ) -> Reply<()> {
        let mut payload = json!({"session_id": session, "key": key});
        if let Some(block) = block {
            payload["block_id"] = json!(block);
        }
        if !prefix.is_empty() {
            payload["prefix"] = json!(prefix);
        }
        let answer = self.ask_in_order("client.key", payload, ACTION_TIMEOUT);
        self.spawn(async move { answer.await.map(drop) })
    }

    /// Answers an [`Update::Perform`](crate::Update::Perform) or an
    /// [`Update::Prompt`](crate::Update::Prompt). For a prompt: `{"text": "…"}`,
    /// `{"ids": ["…"]}` or `{"cancelled": true}`. When the server does not take the answer, the
    /// prompt is still open.
    pub fn answer(&self, call_id: &str, answer: std::result::Result<Value, Refusal>) -> Reply<()> {
        let sent = self.shared.answer(call_id, answer);
        self.spawn(async move { sent?.await })
    }

    /// Asks in the queue of the actions, so that the server does it after the ones before.
    fn ask_in_order(&self, method: &'static str, payload: Value, limit: Duration) -> Reply<Value> {
        let (sender, reply) = oneshot::channel();
        let mut op = Op::new(self.shared.next_op(), method, payload);
        op.reply = Some(sender);
        op.limit = limit;
        let link = self.shared.link();
        let queued = link.and_then(|link| self.shared.queue(link, op));
        self.spawn(async move {
            queued?;
            reply.await.map_err(|_| Error::Closed)?
        })
    }
}

impl Shared {
    /// Sends the answer now, and gives what the server says of it.
    pub fn answer(
        &self,
        call_id: &str,
        answer: std::result::Result<Value, Refusal>,
    ) -> Result<impl Future<Output = Result<()>> + Send + use<>> {
        let mut payload = json!({"call_id": call_id});
        match answer {
            Ok(result) => payload["result"] = result,
            Err(refusal) => payload["error"] = json!(refusal),
        }
        let sent = self.link()?.control.send("client.reply", &payload)?;
        let limit = crate::control::CALL_TIMEOUT;
        Ok(async move { sent.within(limit).await.map(drop) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_is_read_with_what_it_leaves_out() {
        let prompt = json!({"call_id": "1", "prompt": {
            "kind": "pick", "title": "Where?", "items": [{"id": "a", "title": "A"}, {"id": "b"}],
        }});
        let prompt: Prompt = serde_json::from_value(prompt).unwrap();
        let PromptKind::Pick {
            items, multiple, ..
        } = prompt.kind
        else {
            panic!("not a list");
        };
        assert_eq!((items.len(), multiple), (2, false));
        assert_eq!(items[0].title, "A");
    }

    #[test]
    fn an_unknown_question_is_not_read() {
        let prompt = json!({"call_id": "1", "prompt": {"kind": "calendar"}});
        assert!(serde_json::from_value::<Prompt>(prompt).is_err());
    }

    #[test]
    fn a_request_can_have_nothing_but_a_name() {
        let perform = json!({"call_id": "1", "action": "pane.zoom", "args": null,
            "requester": {"client_id": "c", "principal": {"kind": "peer", "transport": "unix"}}});
        let perform: Perform = serde_json::from_value(perform).unwrap();
        assert!(perform.args.is_empty() && perform.block.is_none());
        assert_eq!(perform.requester.principal.kind, "peer");
    }
}
