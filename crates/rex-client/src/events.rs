//! Events of the control connection.

use serde::Deserialize;
use serde_json::Value;

use crate::ids::*;
use crate::requests::{Perform, Prompt};

/// An event the client acts on. The others are skipped, as the protocol asks.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Event {
    SessionCreated(SessionInfo),
    SessionDestroyed(SessionId),
    SessionMoved {
        session: SessionId,
        before: Option<SessionId>,
    },
    /// The session's view has this revision now.
    ViewChanged {
        session: SessionId,
        revision: u64,
    },
    /// Something in the view changed without a revision, or an event was too large to send.
    ViewStale(SessionId),
    BlockCreated {
        session: SessionId,
        block: BlockId,
    },
    BlockClosed(BlockId),
    Block {
        session: SessionId,
        block: BlockId,
        name: String,
        payload: Value,
    },
    /// The keymap of the server may be another one.
    KeymapChanged {
        hash: Option<String>,
    },
    /// A type of block came, went or changed.
    BlockTypesChanged,
    KnownHostsChanged,
    TailscaleChanged,
    Perform(Perform),
    Prompt(Prompt),
    PromptEnded {
        call_id: String,
        reason: String,
    },
    /// The server asks this client for something it cannot do.
    Asked {
        call_id: String,
    },
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct SessionInfo {
    pub session_id: SessionId,
    #[serde(default)]
    pub label: String,
}

#[derive(Deserialize)]
struct Envelope {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    payload: Value,
}

/// `None` for an event the client does not use.
pub(crate) fn parse(event: Value) -> Option<Event> {
    let Envelope { kind, payload } = Envelope::deserialize(event).ok()?;
    Some(match kind.as_str() {
        "session_created" => {
            Event::SessionCreated(SessionInfo::deserialize(payload.get("session")?).ok()?)
        }
        "session_destroyed" => Event::SessionDestroyed(SessionId(id(&payload, "session_id")?)),
        "session_moved" => Event::SessionMoved {
            session: SessionId(id(&payload, "session_id")?),
            before: id(&payload, "before_session_id").map(SessionId),
        },
        "session_event" => {
            let session = SessionId(id(&payload, "session_id")?);
            let inner = Envelope::deserialize(payload.get("event")?).ok()?;
            return parse_session_event(session, inner);
        }
        "event_dropped" => Event::ViewStale(SessionId(id(&payload, "session_id")?)),
        "keymap_changed" => Event::KeymapChanged {
            hash: text(&payload, "hash"),
        },
        "block_creators_changed" => Event::BlockTypesChanged,
        "hosts_changed" => Event::KnownHostsChanged,
        "tailscale_status_changed" => Event::TailscaleChanged,
        "client_perform_requested" => Event::Perform(Perform::deserialize(payload).ok()?),
        "client_prompt_requested" => match Prompt::deserialize(&payload) {
            Ok(prompt) => Event::Prompt(prompt),
            // A kind of question from a newer server.
            Err(_) => Event::Asked {
                call_id: text(&payload, "call_id")?,
            },
        },
        "client_prompt_ended" => Event::PromptEnded {
            call_id: text(&payload, "call_id")?,
            reason: text(&payload, "reason").unwrap_or_default(),
        },
        "client_call_requested" => Event::Asked {
            call_id: text(&payload, "call_id")?,
        },
        _ => return None,
    })
}

fn parse_session_event(session: SessionId, event: Envelope) -> Option<Event> {
    let Envelope { kind, mut payload } = event;
    Some(match kind.as_str() {
        "session_view_changed" => Event::ViewChanged {
            session,
            revision: payload.get("revision")?.as_u64()?,
        },
        "block_availability_changed" => Event::ViewStale(session),
        "block_created" => Event::BlockCreated {
            session,
            block: BlockId(id(&payload, "block_id")?),
        },
        "block_closed" => Event::BlockClosed(BlockId(id(&payload, "block_id")?)),
        "block_event" => Event::Block {
            session,
            block: BlockId(id(&payload, "block_id")?),
            name: payload.get("name")?.as_str()?.to_owned(),
            payload: payload
                .get_mut("payload")
                .map(Value::take)
                .unwrap_or_default(),
        },
        _ => return None,
    })
}

fn text(payload: &Value, name: &str) -> Option<String> {
    payload.get(name)?.as_str().map(str::to_owned)
}

fn id(payload: &Value, name: &str) -> Option<std::sync::Arc<str>> {
    payload.get(name)?.as_str().map(Into::into)
}

/// News from a block that is not part of its status.
#[derive(Clone, Debug, PartialEq)]
pub enum BlockEvent {
    Bell,
    Notification {
        title: String,
        body: String,
    },
    /// A program copied this text (OSC 52).
    Copied(String),
    /// The user selected this text with the mouse, and the server did the selection.
    Selected(String),
    /// The user clicked a link the program printed.
    LinkClicked(String),
    /// Any other event of the block, such as `ports_changed`.
    Other {
        name: String,
        payload: Value,
    },
}

/// Text sent in an event, or to be read apart when it is too large.
#[derive(Debug, PartialEq)]
pub(crate) enum Copy {
    Text(String),
    /// Read it with this block method and id.
    Fetch(&'static str, u64),
}

/// Reads a `clipboard_written` or `selection_copied` event. `None` when there is no text.
pub(crate) fn copy(payload: &Value, method: &'static str) -> Option<Copy> {
    if let Some(text) = payload.get("text").and_then(Value::as_str) {
        return Some(Copy::Text(text.to_owned()));
    }
    let id = payload.get("id")?.as_u64()?;
    let bytes = payload.get("bytes")?.as_u64()?;
    (bytes > 0).then_some(Copy::Fetch(method, id))
}

pub(crate) fn block_event(name: String, payload: Value) -> BlockEvent {
    let text = |field: &str| {
        let value = payload.get(field).and_then(Value::as_str);
        value.unwrap_or_default().to_owned()
    };
    match name.as_str() {
        "bell" => BlockEvent::Bell,
        "desktop_notification" => BlockEvent::Notification {
            title: text("title"),
            body: text("body"),
        },
        "url_clicked" => BlockEvent::LinkClicked(text("url")),
        _ => BlockEvent::Other { name, payload },
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn session_event(kind: &str, payload: Value) -> Value {
        json!({"type": "session_event", "payload": {
            "session_id": "session:1", "event": {"type": kind, "payload": payload},
        }})
    }

    #[test]
    fn reads_a_view_change() {
        let event = parse(session_event(
            "session_view_changed",
            json!({"revision": 9}),
        ));
        let session = SessionId::new("session:1");
        assert_eq!(
            event,
            Some(Event::ViewChanged {
                session,
                revision: 9
            })
        );
    }

    #[test]
    fn reads_a_block_event_without_payload() {
        let event = json!({"block_id": "block:1", "name": "bell"});
        let Some(Event::Block { name, payload, .. }) = parse(session_event("block_event", event))
        else {
            panic!("not a block event");
        };
        assert_eq!(block_event(name, payload), BlockEvent::Bell);
    }

    #[test]
    fn skips_what_it_does_not_know() {
        assert_eq!(
            parse(json!({"type": "new_thing", "payload": {"a": 1}})),
            None
        );
        assert_eq!(parse(session_event("new_thing", json!({}))), None);
        assert_eq!(parse(json!("not an event")), None);
        assert_eq!(parse(json!({"type": "session_destroyed"})), None);
    }

    #[test]
    fn large_copies_are_read_apart() {
        let small = json!({"text": "hi", "id": 1, "bytes": 2});
        let large = json!({"id": 2, "bytes": 90000});
        let empty = json!({"id": 3});
        let read = |payload| copy(payload, "clipboard_read");
        assert_eq!(read(&small), Some(Copy::Text("hi".into())));
        assert_eq!(read(&large), Some(Copy::Fetch("clipboard_read", 2)));
        assert_eq!(read(&empty), None);
    }
}
