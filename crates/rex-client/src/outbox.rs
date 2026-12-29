//! Sends the requests of the app, in order, and applies their answers.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Map, Value};
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::control::{Answer, CALL_TIMEOUT};
use crate::ids::*;
use crate::model::OpId;
use crate::shared::{RETRY_TIMEOUT, Shared, Update, lock};
use crate::view::or_default;
use crate::{Error, Result};

/// Starting a program can take a while.
const CREATE_TIMEOUT: Duration = Duration::from_secs(30);

/// A request that may have changed the screen already.
pub(crate) struct Op {
    pub id: OpId,
    /// The session whose revision the answer gives.
    pub session: Option<SessionId>,
    pub method: &'static str,
    pub payload: Value,
    pub creates: Option<Creates>,
    /// The other session of a moved window: the answer has its revision too.
    pub to_session: Option<SessionId>,
}

/// The ids made here, for which the answer has the real ones.
#[derive(Clone)]
pub(crate) struct Creates {
    pub block: BlockId,
    pub split: Option<SplitId>,
    pub window: Option<WindowId>,
}

impl Op {
    pub fn new(id: OpId, method: &'static str, payload: Value) -> Self {
        Op {
            id,
            session: None,
            method,
            payload,
            creates: None,
            to_session: None,
        }
    }
}

/// Requests leave in order: the server also runs keys, focus and layout changes in order. One
/// that names something not created yet holds the queue until the server gives its id.
pub(crate) async fn run(shared: Arc<Shared>, mut ops: mpsc::UnboundedReceiver<Op>) {
    while let Some(mut op) = ops.recv().await {
        let sent = match fill_ids(&shared, &mut op.payload).await {
            Ok(()) => shared
                .link()
                .and_then(|link| Ok((link.control.send(op.method, &op.payload)?, link))),
            Err(error) => Err(error),
        };
        let shared = shared.clone();
        match sent {
            Ok((answer, link)) => {
                tokio::spawn(async move {
                    let limit = match op.creates {
                        Some(_) => CREATE_TIMEOUT,
                        None => CALL_TIMEOUT,
                    };
                    let mut result = answer.within(limit).await;
                    if op.creates.is_some() && result.as_ref().is_err_and(Error::is_connection) {
                        result =
                            send_again(&shared, op.method, &op.payload, &link.instance_id).await;
                    }
                    finish(&shared, op, result);
                });
            }
            Err(error) => finish(&shared, op, Err(error)),
        }
    }
}

/// Repeats a request that has an idempotency key, after a reconnect. The server gives the first
/// answer again if it already did the work. A restarted server does not remember: give up then.
pub(crate) async fn send_again(
    shared: &Shared,
    method: &str,
    payload: &Value,
    instance_id: &str,
) -> Result<Answer> {
    let link = timeout(RETRY_TIMEOUT, shared.wait_link())
        .await
        .map_err(|_| Error::ConnectionLost)??;
    if link.instance_id != instance_id {
        return Err(Error::ConnectionLost);
    }
    link.control
        .send(method, payload)?
        .within(CREATE_TIMEOUT)
        .await
}

/// Puts the server's ids in the arguments, and waits for the ones that are not there yet.
async fn fill_ids(shared: &Shared, payload: &mut Value) -> Result<()> {
    let Some(fields) = payload.as_object_mut() else {
        return Ok(());
    };
    for id in ids_in(fields) {
        if let Value::String(text) = id
            && is_pending(text)
        {
            *text = shared.real_id(text).await?.to_string();
        }
    }
    Ok(())
}

/// The values of `…_id` and `…_ids`. Other fields can hold typed text, which must not be read.
fn ids_in(fields: &mut Map<String, Value>) -> Vec<&mut Value> {
    let mut ids = Vec::new();
    for (name, value) in fields {
        if name.ends_with("_id") {
            ids.push(value);
        } else if name.ends_with("_ids")
            && let Value::Array(list) = value
        {
            ids.extend(list);
        }
    }
    ids
}

#[derive(Deserialize, Default)]
struct Done {
    revision: Option<u64>,
    to_revision: Option<u64>,
    window_id: Option<WindowId>,
    #[serde(default, deserialize_with = "or_default")]
    block_ids: Vec<BlockId>,
    #[serde(default, deserialize_with = "or_default")]
    split_ids: Vec<SplitId>,
}

fn finish(shared: &Arc<Shared>, op: Op, result: Result<Answer>) {
    let answer = match result {
        Ok(answer) => answer,
        Err(error) => {
            if let Some(creates) = &op.creates {
                name_created(shared, creates, None);
            }
            shared.fail(op.id, op.method, error);
            refresh_after(shared, op.session);
            return;
        }
    };
    // Some answers are empty, or have other fields.
    let done = Done::deserialize(&answer.payload).unwrap_or_default();
    if let Some(creates) = &op.creates {
        name_created(shared, creates, Some(&done));
    }
    shared.edit(|model| {
        if let (Some(session), Some(revision)) = (&op.session, done.revision) {
            model.confirm(op.id, session, revision);
        }
        if let (Some(session), Some(revision)) = (&op.to_session, done.to_revision) {
            model.confirm(op.id, session, revision);
        }
    });
    refresh_after(shared, op.session);
    refresh_after(shared, op.to_session);
}

fn refresh_after(shared: &Arc<Shared>, session: Option<SessionId>) {
    if let Some(session) = session {
        crate::connection::refresh(shared, &session);
    }
}

fn name_created(shared: &Shared, creates: &Creates, done: Option<&Done>) {
    let block = done.and_then(|done| done.block_ids.first());
    if let Some(split) = &creates.split {
        let real = done.and_then(|done| done.split_ids.first());
        shared.name(split.as_str(), real.map(SplitId::as_str));
    }
    if let Some(window) = &creates.window {
        let real = done.and_then(|done| done.window_id.as_ref());
        shared.name(window.as_str(), real.map(WindowId::as_str));
    }
    shared.name(creates.block.as_str(), block.map(BlockId::as_str));
    if let Some(block) = block {
        shared.update(Update::Created {
            pending: creates.block.clone(),
            block: block.clone(),
        });
    }
}

/// Requests where only the last one counts, such as the size of a pane while it is dragged. The
/// server may run block methods out of order, so there is one on its way for each key, and the
/// newest one waits.
#[derive(Default)]
pub(crate) struct Latest(Mutex<HashMap<String, Option<Op>>>);

impl Latest {
    pub fn send(&self, shared: &Arc<Shared>, key: String, op: Op) {
        let mut waiting = lock(&self.0);
        if let Some(next) = waiting.get_mut(&key) {
            let replaced = next.replace(op);
            drop(waiting);
            if let Some(replaced) = replaced {
                shared.edit(|model| model.cancel(replaced.id));
            }
            return;
        }
        waiting.insert(key.clone(), None);
        drop(waiting);
        let shared = shared.clone();
        shared.runtime.clone().spawn(async move {
            let mut next = Some(op);
            while let Some(mut op) = next {
                let result = match fill_ids(&shared, &mut op.payload).await {
                    Ok(()) => shared.call(op.method, &op.payload).await,
                    Err(error) => Err(error),
                };
                finish(&shared, op, result);
                next = shared.latest.next(&key);
            }
        });
    }

    fn next(&self, key: &str) -> Option<Op> {
        let mut waiting = lock(&self.0);
        let next = waiting.get_mut(key).and_then(Option::take);
        if next.is_none() {
            waiting.remove(key);
        }
        next
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn finds_ids_but_not_typed_text() {
        let mut payload = json!({
            "block_id": "pending:1",
            "block_ids": ["pending:2", "block:3"],
            "event": {"type": "paste", "payload": {"text": "pending:4", "x_id": "pending:5"}},
        });
        let ids = ids_in(payload.as_object_mut().unwrap());
        assert_eq!(ids, ["pending:1", "pending:2", "block:3"]);
    }
}
