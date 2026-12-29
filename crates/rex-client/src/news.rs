//! Applies the events of the server.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::calls::parse;
use crate::catalog;
use crate::control::{Events, Numbered};
use crate::events::{self, Copy, Event};
use crate::ids::*;
use crate::known_hosts;
use crate::requests::Refusal;
use crate::shared::{Shared, Update, lock};
use crate::sync::{attach, read_status, refresh};
use crate::{BlockEvent, Result};

/// Handles the events of one connection until it ends.
pub(crate) async fn handle_events(shared: &Arc<Shared>, events: &mut Events) {
    while let Some(Numbered { seq, event }) = events.recv().await {
        if let Some(event) = events::parse(event) {
            handle_event(shared, seq, event);
        }
    }
}

fn handle_event(shared: &Arc<Shared>, seq: u64, event: Event) {
    match event {
        Event::SessionCreated(info) => {
            let session = info.session_id;
            if shared.model().add_session(&session)
                && let Ok(link) = shared.link()
            {
                attach(shared, &link.control, session);
            }
        }
        Event::SessionDestroyed(session) => shared.edit(|model| model.remove_session(&session)),
        Event::SessionMoved { session, before } => {
            shared.edit(|model| model.move_session(&session, before.as_ref()));
        }
        Event::ViewChanged { session, revision } => {
            shared.model().view_changed(&session, Some(revision));
            refresh(shared, &session);
        }
        Event::ViewStale(session) => {
            shared.model().view_changed(&session, None);
            refresh(shared, &session);
        }
        Event::BlockCreated { session, block } => {
            // A block that comes from another session already has a status to read.
            if let Ok(link) = shared.link() {
                read_status(shared, &link.control, &session, &block);
            }
        }
        Event::BlockClosed(block) => {
            shared.model().remove_block(&block);
            lock(&shared.wishes).remove(&block);
            lock(&shared.watchers).closed(&block);
        }
        Event::Block {
            session,
            block,
            name,
            payload,
        } => {
            let state = shared.model().state();
            let me = state.server.as_ref().map(|server| &server.client_id);
            let news = lock(&shared.watchers).send(me, &block, (name, payload));
            let Some((name, payload)) = news else {
                return;
            };
            let status = shared.model().status_event(&block, &name, seq, &payload);
            match status {
                Some(true) => shared.changed(),
                Some(false) => {}
                None => block_event(shared, session, block, name, payload),
            }
        }
        Event::KeymapChanged { hash } => shared.update(Update::KeymapChanged { hash }),
        Event::BlockTypesChanged => {
            if let Ok(link) = shared.link() {
                catalog::refresh(shared, link);
            }
            // The keymap has the keys of the blocks too. Its new hash is not known.
            shared.update(Update::KeymapChanged { hash: None });
        }
        Event::TailscaleChanged => shared.update(Update::TailscaleChanged),
        Event::KnownHostsChanged => {
            if let Ok(link) = shared.link() {
                known_hosts::refresh(shared, link);
            }
        }
        Event::Perform(perform) => shared.update(Update::Perform(perform)),
        Event::Prompt(prompt) => shared.update(Update::Prompt(prompt)),
        Event::PromptEnded { call_id, reason } => {
            shared.update(Update::PromptEnded { call_id, reason });
        }
        Event::Asked { call_id } => {
            // Lets the other apps answer instead of making the server wait for this one.
            let refusal = Refusal::new("not_supported", "This app cannot do it.");
            let _ = shared.answer(&call_id, Err(refusal));
        }
    }
}

fn block_event(
    shared: &Arc<Shared>,
    session: SessionId,
    block: BlockId,
    name: String,
    payload: Value,
) {
    let (copy, event): (_, fn(String) -> BlockEvent) = match name.as_str() {
        "clipboard_written" => (events::copy(&payload, "clipboard_read"), BlockEvent::Copied),
        "selection_copied" => (events::copy(&payload, "blob_read"), BlockEvent::Selected),
        // The size comes in the terminal's stream, at the right place.
        "size_changed" => return,
        _ => {
            let event = events::block_event(name, payload);
            shared.update(Update::Block {
                session,
                block,
                event,
            });
            return;
        }
    };
    let Some(copy) = copy else {
        return;
    };
    let number = shared.count_copy(&name);
    match copy {
        Copy::Text(text) => shared.update(Update::Block {
            session,
            block,
            event: event(text),
        }),
        Copy::Fetch(method, id) => {
            let shared = shared.clone();
            shared.runtime.clone().spawn(async move {
                match read_blob(&shared, &session, &block, method, id).await {
                    Ok(text) => {
                        let event = event(text);
                        let update = Update::Block {
                            session,
                            block,
                            event,
                        };
                        shared.late_copy(&name, number, update);
                    }
                    Err(error) => log::warn!("could not read a large copy: {error}"),
                }
            });
        }
    }
}

/// Reads a text that was too large for an event, part by part.
async fn read_blob(
    shared: &Shared,
    session: &SessionId,
    block: &BlockId,
    method: &str,
    id: u64,
) -> Result<String> {
    #[derive(Deserialize)]
    struct Part {
        data: String,
        eof: bool,
    }
    const PART_BYTES: usize = 512 * 1024;
    let mut text = String::new();
    loop {
        let args = json!({"id": id, "offset": text.len(), "max_bytes": PART_BYTES});
        let answer = shared.call_block(session, block, method, args).await?;
        let part: Part = parse(method, answer.payload)?;
        text.push_str(&part.data);
        if part.eof || part.data.is_empty() {
            return Ok(text);
        }
    }
}

#[cfg(test)]
mod tests {
    use futures_util::SinkExt;
    use tokio::sync::mpsc;
    use tokio_tungstenite::tungstenite::Message;

    use super::*;
    use crate::testing::{Parts, Place, connect, parts, read};

    fn copied(seq: u64, payload: Value) -> Numbered {
        let event = json!({"type": "session_event", "payload": {
            "session_id": "session:1", "event": {"type": "block_event", "payload": {
                "block_id": "block:1", "name": "clipboard_written", "payload": payload,
            }},
        }});
        Numbered { seq, event }
    }

    #[tokio::test]
    async fn a_large_copy_does_not_replace_a_newer_one() {
        let (place, listener) = Place::new("copies");
        let Parts {
            shared,
            mut updates,
            ..
        } = parts(&place);
        let mut server = connect(&shared, &listener).await;
        let (sender, mut events) = mpsc::unbounded_channel();
        let large = json!({"id": 1, "bytes": 90000});
        sender.send(copied(1, large)).unwrap();
        let handled = shared.clone();
        tokio::spawn(async move { handle_events(&handled, &mut events).await });
        let request = read(&mut server).await;
        let small = json!({"text": "new"});
        sender.send(copied(2, small)).unwrap();
        let next = updates.recv().await;
        let is_new = |update: &Option<Update>| {
            let event = BlockEvent::Copied("new".into());
            matches!(update, Some(Update::Block { event: found, .. }) if *found == event)
        };
        assert!(is_new(&next), "{next:?}");

        let answer = json!({"type": "response", "id": request["id"], "payload": {
            "data": "old", "eof": true,
        }});
        let answer = Message::text(answer.to_string());
        server.send(answer).await.unwrap();
        sender.send(copied(3, json!({"text": "new"}))).unwrap();
        // Time for the task that reads the old one.
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(is_new(&updates.recv().await));
        let more = updates.try_recv();
        assert!(more.is_err(), "{more:?}");
    }
}
