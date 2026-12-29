//! What the caller's thread and the tasks share.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::runtime::Handle;
use tokio::sync::{Notify, mpsc, watch};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use crate::backoff::Waits;
use crate::chain;
use crate::control::{Answer, Control};
use crate::dial::Dialer;
use crate::events::BlockEvent;
use crate::helper::Held;
use crate::ids::*;
use crate::model::{Model, OpId};
use crate::outbox::{Latest, Op, Task};
use crate::peers::Peers;
use crate::requests::{Perform, Prompt};
use crate::rex::Options;
use crate::socket::Socket;
use crate::sound::Sounds;
use crate::spec::{TermSize, Theme};
use crate::transfer::Copies;
use crate::watchers::Watchers;
use crate::way::Waiting;
use crate::{Error, Result};

/// News for the app.
#[derive(Clone, Debug, PartialEq)]
pub enum Update {
    /// `Rex::state` changed. Several changes in a row make one update.
    Changed,
    /// The server created what `Rex::split` or `Rex::new_window` returned as a pending block.
    /// The pending id still works, but the state now shows the real one.
    Created { pending: BlockId, block: BlockId },
    /// The server refused an action, or did not answer. What it changed on screen is undone.
    /// `id` is the number that a function such as `Rex::close_block` gave.
    Failed {
        id: u64,
        action: String,
        error: Error,
    },
    Block {
        session: SessionId,
        block: BlockId,
        event: BlockEvent,
    },
    /// Ask for the keymap again, unless the one in use has this hash.
    KeymapChanged { hash: Option<String> },
    /// The Tailscale of the server may be in another state, or the client has just connected.
    /// `server.status` says it.
    TailscaleChanged,
    /// Someone asks the app to perform one of its actions. Answer with [`crate::Rex::answer`].
    Perform(Perform),
    /// An action asks the user something. Answer with [`crate::Rex::answer`].
    Prompt(Prompt),
    /// Close the prompt with this `call_id`: it needs no answer any more.
    PromptEnded { call_id: String, reason: String },
}

/// The connection in use.
#[derive(Clone)]
pub(crate) struct Link {
    pub control: Control,
    /// Which run of the server this is.
    pub instance_id: String,
}

pub(crate) struct Shared {
    pub runtime: Handle,
    pub dialer: Dialer,
    /// The server and this client see the same files.
    pub same_computer: bool,
    pub waits: Waits,
    pub peers: Peers,
    /// See [`crate::Options::expects`].
    pub expects: Mutex<Option<String>>,
    /// See [`crate::Rex::vouch`].
    pub vouched: AtomicBool,
    model: Mutex<Model>,
    updates: mpsc::UnboundedSender<Update>,
    /// True while an unread `Update::Changed` is in the queue.
    pub change_queued: Arc<AtomicBool>,
    pub link: watch::Sender<Option<Link>>,
    pub outbox: mpsc::UnboundedSender<Task>,
    pub latest: Latest,
    /// Wakes what waits for the server's id of something created here.
    named: Notify,
    /// Ends the wait before the next attempt to connect.
    pub retry: Notify,
    pub closing: watch::Sender<bool>,
    /// Who waits for the answer to the question on screen.
    pub waiting: Mutex<Waiting>,
    /// What we last asked for each terminal, to ask again on each new connection.
    pub wishes: Mutex<HashMap<BlockId, Wish>>,
    pub streams: Mutex<crate::terminal::readers::Streams>,
    pub tickets: Mutex<crate::terminal::ticket::Tickets>,
    /// The blocks without a window that we use.
    pub helpers: Mutex<HashMap<BlockId, Held>>,
    /// Held while a helper is taken or given back, so that neither comes in the middle of the
    /// other.
    pub taking: tokio::sync::Mutex<()>,
    pub watchers: Mutex<Watchers>,
    pub transfers: Arc<Copies>,
    pub sounds: Sounds,
    /// How many copies came, for each kind of event.
    copies: Mutex<HashMap<String, u64>>,
    next_op: AtomicU64,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Wish {
    pub size: Option<TermSize>,
    pub theme: Option<Theme>,
}

impl Shared {
    pub fn new(
        runtime: Handle,
        options: &Options,
        updates: mpsc::UnboundedSender<Update>,
        outbox: mpsc::UnboundedSender<Task>,
    ) -> Self {
        Shared {
            runtime,
            dialer: Dialer::new(options.address.clone(), options.programs.clone()),
            same_computer: options.same_computer,
            waits: options.waits,
            peers: options.peers.clone(),
            expects: options.expects.clone().into(),
            vouched: options.vouched.into(),
            model: Mutex::default(),
            updates,
            change_queued: Arc::default(),
            link: watch::Sender::new(None),
            outbox,
            latest: Latest::default(),
            named: Notify::new(),
            retry: Notify::new(),
            closing: watch::Sender::new(false),
            waiting: Mutex::default(),
            wishes: Mutex::default(),
            streams: Mutex::default(),
            tickets: Mutex::default(),
            helpers: Mutex::default(),
            taking: tokio::sync::Mutex::default(),
            watchers: Mutex::default(),
            transfers: Arc::default(),
            sounds: Sounds::default(),
            copies: Mutex::default(),
            next_op: AtomicU64::new(1),
        }
    }

    /// Never hold it across an `await`.
    pub fn model(&self) -> MutexGuard<'_, Model> {
        lock(&self.model)
    }

    pub fn next_op(&self) -> OpId {
        self.next_op.fetch_add(1, Ordering::Relaxed)
    }

    pub fn update(&self, update: Update) {
        // Nobody reads the updates any more: nothing to tell.
        let _ = self.updates.send(update);
    }

    /// Notes a new copy. Returns its number.
    pub fn count_copy(&self, kind: &str) -> u64 {
        let mut copies = lock(&self.copies);
        let count = copies.entry(kind.to_owned()).or_default();
        *count += 1;
        *count
    }

    /// Tells the app about a copy that took time to read, unless a newer one came meanwhile.
    pub fn late_copy(&self, kind: &str, number: u64, update: Update) {
        let copies = lock(&self.copies);
        if copies.get(kind) == Some(&number) {
            self.update(update);
        }
    }

    pub fn changed(&self) {
        if !self.change_queued.swap(true, Ordering::AcqRel) {
            self.update(Update::Changed);
        }
    }

    /// Edits the model, then tells the app if what it sees changed.
    pub fn edit<T>(&self, edit: impl FnOnce(&mut Model) -> T) -> T {
        let mut model = self.model();
        let result = edit(&mut model);
        let changed = model.publish();
        drop(model);
        if changed {
            self.changed();
        }
        result
    }

    /// Shows a change now and sends its request.
    pub fn act(
        &self,
        session: &SessionId,
        mut op: Op,
        change: impl FnOnce(&mut Model, OpId),
    ) -> Result<()> {
        let link = match &op.chain {
            Some(step) => step.link(),
            None => self.link()?,
        };
        op.session = Some(session.clone());
        self.edit(|model| {
            change(model, op.id);
            // Sent under the lock, so requests leave in the order of the changes.
            self.queue(link, op)
        })
    }

    /// Sends a request after the ones before it, if this connection is still there then.
    pub fn queue(&self, link: Link, mut op: Op) -> Result<()> {
        op.link = Some(link);
        let Some(op) = chain::put_off(op) else {
            return Ok(());
        };
        let task = Task::Send(Box::new(op));
        self.outbox.send(task).map_err(|_| Error::Closed)
    }

    pub fn fail(&self, op: OpId, action: &str, error: Error) {
        log::warn!("{action} failed: {error}");
        self.edit(|model| model.cancel(op));
        self.update(Update::Failed {
            id: op,
            action: action.to_owned(),
            error,
        });
    }

    /// Notes the server's id of something created here, or that it was refused.
    pub fn name(&self, pending: &str, real: Option<&str>) {
        self.edit(|model| model.name(pending, real));
        let wish = lock(&self.wishes).remove(&BlockId::new(pending));
        if let (Some(wish), Some(real)) = (wish, real) {
            lock(&self.wishes).insert(BlockId::new(real), wish);
        }
        self.named.notify_waiters();
        // The state can be the same, but not what `made` says.
        self.changed();
    }

    /// What the server made of this id.
    pub fn made<Id: Clone>(&self, id: &Id, text: &str, new: fn(&str) -> Id) -> Made<Id> {
        if !is_pending(text) {
            return Made::As(id.clone());
        }
        match self.model().names.get(text) {
            None => Made::Waiting,
            Some(None) => Made::Refused,
            Some(Some(real)) => Made::As(new(&real)),
        }
    }

    /// Waits for the server's id of something created here.
    pub async fn real_id(&self, id: &str) -> Result<Arc<str>> {
        if !is_pending(id) {
            return Ok(id.into());
        }
        loop {
            // Made before the check, so a name that comes in between is not missed.
            let named = self.named.notified();
            let name = self.model().names.get(id);
            match name {
                Some(Some(real)) => return Ok(real),
                Some(None) => return Err(Error::Unknown("block")),
                None => named.await,
            }
        }
    }

    pub fn send_size(self: &Arc<Self>, session: &SessionId, block: &BlockId, size: TermSize) {
        self.send_latest("resize", session, block, json!(size));
    }

    pub fn send_theme(self: &Arc<Self>, session: &SessionId, block: &BlockId, theme: &Theme) {
        self.send_latest("set_theme", session, block, json!(theme));
    }

    fn send_latest(
        self: &Arc<Self>,
        method: &str,
        session: &SessionId,
        block: &BlockId,
        args: Value,
    ) {
        let payload = block_payload(session, block, method, args);
        let op = Op::new(self.next_op(), "block.method", payload);
        self.latest.send(self, format!("{method} {block}"), op);
    }

    pub fn link(&self) -> Result<Link> {
        self.link.borrow().clone().ok_or(Error::NotConnected)
    }

    /// Waits until the server is connected.
    pub async fn wait_link(&self) -> Result<Link> {
        let mut links = self.link.subscribe();
        let open = |link: &Option<Link>| link.as_ref().is_some_and(|link| link.control.is_open());
        let link = links.wait_for(open).await;
        let link = link.map_err(|_| Error::Closed)?.clone();
        link.ok_or(Error::NotConnected)
    }

    /// Opens a data connection. When the server must be a known one, the control connection says
    /// first that it still is.
    pub async fn open_data(
        &self,
        subprotocol: &'static str,
        limits: WebSocketConfig,
    ) -> Result<Socket> {
        let is_checked = lock(&self.expects).is_some();
        if is_checked {
            self.wait_link().await?;
        }
        self.dialer.open_data(subprotocol, limits).await
    }

    pub async fn call(&self, method: &str, payload: &Value) -> Result<Answer> {
        self.link()?.control.call(method, payload).await
    }

    pub async fn call_block(
        &self,
        session: &SessionId,
        block: &BlockId,
        method: &str,
        args: Value,
    ) -> Result<Answer> {
        let payload = block_payload(session, block, method, args);
        self.call("block.method", &payload).await
    }
}

/// `block.method` works for every block that is drawn as a terminal, whatever made it.
pub(crate) fn block_payload(
    session: &SessionId,
    block: &BlockId,
    method: &str,
    args: Value,
) -> Value {
    json!({
        "session_id": session, "block_id": block, "method": method, "args": args,
    })
}

/// A panic in another thread does not make the data unusable here.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How long to wait for the server to come back before giving up a request that is safe to
/// send twice.
pub(crate) const RETRY_TIMEOUT: Duration = Duration::from_secs(30);
