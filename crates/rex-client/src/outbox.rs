//! Sends the requests of the app, in order, and applies their answers.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Map, Value};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;
use tokio::time::timeout;

use crate::chain;
use crate::control::{Answer, CALL_TIMEOUT, Pending};
use crate::ids::*;
use crate::model::OpId;
use crate::shared::{Link, RETRY_TIMEOUT, Shared, Update, lock};
use crate::view::or_default;
use crate::{Error, Result};

/// Starting a program can take a while.
const CREATE_TIMEOUT: Duration = Duration::from_secs(30);

/// A request that may have changed the screen already.
pub(crate) struct Op {
    pub id: OpId,
    /// The connection it was asked on. Set when it enters the queue.
    pub link: Option<Link>,
    /// The session whose revision the answer gives.
    pub session: Option<SessionId>,
    pub method: &'static str,
    pub payload: Value,
    pub creates: Option<Creates>,
    /// The other session of a moved window: the answer has its revision too.
    pub to_session: Option<SessionId>,
    /// Holds the next requests until the answer, for a method the server does not run in order.
    pub hold: bool,
    /// The split that a moved block makes. Its pending id gets the real one from the answer.
    pub splits: Option<SplitId>,
    /// The same for the floating layer that a request makes.
    pub layers: Option<LayerId>,
    /// The other requests it goes with.
    pub chain: Option<chain::Step>,
    /// Who waits for the answer. Without one, a failure is an update.
    pub reply: Option<oneshot::Sender<Result<Value>>>,
    pub limit: Duration,
}

/// What goes through the queue.
pub(crate) enum Task {
    Send(Box<Op>),
    /// Say when everything that holds the queue before it was answered.
    Mark(oneshot::Sender<()>),
    /// After the last request of a chain.
    EndChain(Arc<chain::Chain>),
    /// Close the client, after everything before it was answered.
    Close,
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
            link: None,
            session: None,
            method,
            payload,
            creates: None,
            to_session: None,
            hold: false,
            splits: None,
            layers: None,
            chain: None,
            reply: None,
            limit: CALL_TIMEOUT,
        }
    }

    /// Whether its result shows before the answer.
    pub fn shows(&self) -> bool {
        !self.chain.as_ref().is_some_and(chain::Step::is_repair)
    }

    fn cleans(&self) -> bool {
        self.chain.as_ref().is_some_and(chain::Step::cleans)
    }
}

/// Requests leave in order: the server also runs keys, focus and layout changes in order. One
/// that names something not created yet holds the queue until the server gives its id.
pub(crate) async fn run(shared: Arc<Shared>, mut tasks: mpsc::UnboundedReceiver<Task>) {
    let mut answers = JoinSet::new();
    while let Some(task) = tasks.recv().await {
        // Forgets the ones that are done.
        while answers.try_join_next().is_some() {}
        let mut op = match task {
            Task::Send(op) => op,
            Task::Mark(reached) => {
                let _ = reached.send(());
                continue;
            }
            Task::EndChain(chain) => {
                chain.end(&shared);
                continue;
            }
            Task::Close => {
                // The server drops what it is still doing for a client that leaves.
                answers.join_all().await;
                shared.closing.send_replace(true);
                return;
            }
        };
        if !op.chain.as_ref().is_none_or(chain::Step::leaves) {
            forget(&shared, &op);
            continue;
        }
        if fill_ids(&shared, &mut op.payload).await.is_err() {
            op.chain.iter().for_each(chain::Step::failed);
            forget(&shared, &op);
            continue;
        }
        if op.cleans() {
            let _ = shared.wait_link().await;
        }
        // Sent here, and not in the task, to keep the order.
        let sent = send(&shared, &op);
        let hold = op.hold;
        let answered = wait_answer(shared.clone(), *op, sent);
        if hold {
            answered.await;
        } else {
            answers.spawn(answered);
        }
    }
}

/// Drops a request about something that was not created. The app knows that the creation failed:
/// this only follows from it. What the request was to create will not come either.
fn forget(shared: &Shared, op: &Op) {
    shared.edit(|model| model.cancel(op.id));
    name_parts(shared, op, None);
    if let Some(creates) = &op.creates {
        name_created(shared, creates, None);
    }
}

/// A request on its way, and the run of the server that got it.
struct Sent {
    answer: Pending,
    instance_id: String,
}

/// Only what creates something, or cleans up after a chain, may leave on a later connection than
/// its own: typed keys must not reach a program long after they were typed.
fn send(shared: &Shared, op: &Op) -> Result<Sent> {
    let link = match &op.link {
        Some(link) if op.creates.is_none() && !op.cleans() => link.clone(),
        _ => shared.link()?,
    };
    if !link.control.is_open() {
        return Err(Error::NotConnected);
    }
    Ok(Sent {
        answer: link.control.send(op.method, &op.payload)?,
        instance_id: link.instance_id,
    })
}

async fn wait_answer(shared: Arc<Shared>, op: Op, sent: Result<Sent>) {
    let limit = match op.creates {
        Some(_) => CREATE_TIMEOUT,
        None => op.limit,
    };
    // `None`: the request never left, so any server can get it.
    let mut instance_id = None;
    let mut result = match sent {
        Ok(sent) => {
            instance_id = Some(sent.instance_id);
            answer_of(sent.answer, limit, op.chain.as_ref()).await
        }
        Err(error) => Err(error),
    };
    if op.creates.is_some() && result.as_ref().is_err_and(Error::is_connection) {
        // What a chain made must be known, to be taken away.
        let patience = match op.chain {
            Some(_) => Duration::MAX,
            None => RETRY_TIMEOUT,
        };
        let instance_id = instance_id.as_deref();
        let chain = op.chain.as_ref();
        result = send_again(
            &shared,
            op.method,
            &op.payload,
            instance_id,
            patience,
            chain,
        )
        .await;
    }
    while op.creates.is_none() && op.cleans() && result.as_ref().is_err_and(Error::is_connection) {
        let chain = op.chain.as_ref();
        result = send_again(&shared, op.method, &op.payload, None, Duration::MAX, chain).await;
    }
    finish(&shared, op, result);
}

/// Repeats a request that has an idempotency key, after a reconnect. The server gives the first
/// answer again if it already did the work. Another run of the server does not remember: give up
/// then. `instance_id` is the run that may have the request, and `patience` how long to wait for
/// the server.
pub(crate) async fn send_again(
    shared: &Shared,
    method: &str,
    payload: &Value,
    instance_id: Option<&str>,
    patience: Duration,
    chain: Option<&chain::Step>,
) -> Result<Answer> {
    let link = timeout(patience, shared.wait_link())
        .await
        .map_err(|_| Error::ConnectionLost)??;
    if instance_id.is_some_and(|id| id != link.instance_id) {
        return Err(Error::ConnectionLost);
    }
    let sent = link.control.send(method, payload)?;
    answer_of(sent, CREATE_TIMEOUT, chain).await
}

/// Its chain keeps a request that gets no answer in time.
async fn answer_of(
    mut sent: Pending,
    limit: Duration,
    chain: Option<&chain::Step>,
) -> Result<Answer> {
    let result = sent.wait(limit).await;
    if let (Err(Error::Timeout { .. }), Some(step)) = (&result, chain) {
        step.had_no_answer(sent);
    }
    result
}

/// Puts the server's ids in the arguments, and waits for the ones that are not there yet. Fails
/// when the server refused to create one of them.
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
    layer_id: Option<LayerId>,
    #[serde(default, deserialize_with = "or_default")]
    block_ids: Vec<BlockId>,
    #[serde(default, deserialize_with = "or_default")]
    split_ids: Vec<SplitId>,
    created_split_id: Option<SplitId>,
}

fn finish(shared: &Arc<Shared>, mut op: Op, result: Result<Answer>) {
    if let Some(reply) = op.reply.take() {
        let _ = reply.send(result.map(|answer| answer.payload));
        return;
    }
    let answer = match result {
        Ok(answer) => answer,
        Err(error) => {
            op.chain.iter().for_each(chain::Step::failed);
            match op.shows() {
                true => shared.fail(op.id, op.method, error),
                // The refusal it follows was already told.
                false => log::warn!("{} failed after another refusal: {error}", op.method),
            }
            name_parts(shared, &op, None);
            if let Some(creates) = &op.creates {
                name_created(shared, creates, None);
            }
            refresh_after(shared, op.session);
            return;
        }
    };
    // Some answers are empty, or have other fields.
    let done = Done::deserialize(&answer.payload).unwrap_or_default();
    name_parts(shared, &op, Some(&done));
    if let Some(creates) = &op.creates {
        name_created(shared, creates, Some(&done));
    }
    shared.edit(|model| {
        model.confirm_move(op.id);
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
        crate::sync::refresh(shared, &session);
    }
}

/// Gives the ids of the split and the layer that came with the request.
fn name_parts(shared: &Shared, op: &Op, done: Option<&Done>) {
    if let Some(split) = &op.splits {
        let real = done.and_then(|done| done.created_split_id.as_ref());
        shared.name(split.as_str(), real.map(SplitId::as_str));
    }
    if let Some(layer) = &op.layers {
        let real = done.and_then(|done| done.layer_id.as_ref());
        shared.name(layer.as_str(), real.map(LayerId::as_str));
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
                // It can be about panes that a request before it moves.
                let (mark, reached) = oneshot::channel();
                let _ = shared.outbox.send(Task::Mark(mark));
                let _ = reached.await;
                if fill_ids(&shared, &mut op.payload).await.is_ok() {
                    let result = shared.call(op.method, &op.payload).await;
                    finish(&shared, op, result);
                } else {
                    forget(&shared, &op);
                }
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
mod tests;
