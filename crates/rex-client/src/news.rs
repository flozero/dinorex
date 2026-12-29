//! Applies the events of the server.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::calls::parse;
use crate::control::{Events, Numbered};
use crate::events::{self, Copy, Event};
use crate::ids::*;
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
        }
        Event::Block {
            session,
            block,
            name,
            payload,
        } => {
            let status = shared.model().status_event(&block, &name, seq, &payload);
            match status {
                Some(true) => shared.changed(),
                Some(false) => {}
                None => block_event(shared, session, block, name, payload),
            }
        }
        Event::Asked { call_id } => {
            // Lets the other apps answer instead of making the server wait for this one.
            let refusal = json!({
                "call_id": call_id,
                "error": {"code": "not_supported", "message": "not supported yet"},
            });
            if let Ok(link) = shared.link() {
                let _ = link.control.send("client.reply", &refusal);
            }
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
    match copy {
        None => {}
        Some(Copy::Text(text)) => shared.update(Update::Block {
            session,
            block,
            event: event(text),
        }),
        Some(Copy::Fetch(method, id)) => {
            let shared = shared.clone();
            shared.runtime.clone().spawn(async move {
                match read_blob(&shared, &session, &block, method, id).await {
                    Ok(text) => shared.update(Update::Block {
                        session,
                        block,
                        event: event(text),
                    }),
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
