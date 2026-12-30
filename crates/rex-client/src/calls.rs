//! Questions to the server. Nothing here changes the screen before the answer.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tokio::time::timeout;

use crate::ids::*;
use crate::outbox::{Op, send_again};
use crate::rex::{Reply, Rex};
use crate::shared::RETRY_TIMEOUT;
use crate::spec::BlockSpec;
use crate::status::{Processes, Program};
use crate::view::or_default;
use crate::{Error, Result};

/// How long a new session waits for a connection.
const CUT: Duration = Duration::from_secs(2);

/// What `Rex::undo_close` brought back.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Reopened {
    #[serde(rename = "session_id")]
    pub session: SessionId,
    #[serde(rename = "window_id")]
    pub window: Option<WindowId>,
    #[serde(rename = "block_id")]
    pub block: Option<BlockId>,
}

/// A block with what it can do.
#[derive(Clone, Debug, Deserialize)]
pub struct BlockDetails {
    pub block: crate::view::Block,
    /// The methods, events, actions and default keys of the block, as the server writes them.
    #[serde(default)]
    pub api: Value,
}

/// The size a terminal has, and who decides it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CurrentSize {
    pub columns: u32,
    pub rows: u32,
    pub cell_width_px: u32,
    pub cell_height_px: u32,
    pub owner: Option<ClientId>,
}

impl Rex {
    /// Calls any method of the server. For what this crate has no function for.
    pub fn call(&self, method: &str, payload: Value) -> Reply<Value> {
        let shared = self.shared.clone();
        let method = method.to_owned();
        self.spawn(async move { Ok(shared.call(&method, &payload).await?.payload) })
    }

    /// Calls a method of a block, such as `clear`.
    pub fn call_block(
        &self,
        session: &SessionId,
        block: &BlockId,
        method: &'static str,
        args: Value,
    ) -> Reply<Value> {
        self.ask_block(session, block, method, args)
    }

    pub(crate) fn ask_block<T>(
        &self,
        session: &SessionId,
        block: &BlockId,
        method: &'static str,
        args: Value,
    ) -> Reply<T>
    where
        T: for<'de> Deserialize<'de> + Send + 'static,
    {
        let shared = self.shared.clone();
        let session = session.clone();
        let block = block.clone();
        self.spawn(async move {
            let block = BlockId(shared.real_id(block.as_str()).await?);
            let answer = shared.call_block(&session, &block, method, args).await?;
            parse(method, answer.payload)
        })
    }

    /// Creates a session with one window. The state has it a moment after the answer.
    pub fn create_session(&self, label: Option<&str>, block: &BlockSpec) -> Reply<SessionId> {
        #[derive(Deserialize)]
        struct Created {
            session_id: SessionId,
        }
        const METHOD: &str = "session.create";
        let mut payload = json!({
            "initial_windows": [{"layout": block.to_layout()}],
            "idempotency_key": idempotency_key(),
        });
        if let Some(label) = label {
            payload["label"] = label.into();
        }
        let shared = self.shared.clone();
        self.spawn(async move {
            // A connection that is cut mostly comes back at once.
            let link = timeout(CUT, shared.wait_link()).await;
            let link = link.map_err(|_| Error::NotConnected)??;
            let mut answer = link.control.call(METHOD, &payload).await;
            if answer.as_ref().is_err_and(Error::is_connection) {
                let run = Some(link.instance_id.as_str());
                answer = send_again(&shared, METHOD, &payload, run, RETRY_TIMEOUT, None).await;
            }
            let created: Created = parse(METHOD, answer?.payload)?;
            Ok(created.session_id)
        })
    }

    /// Brings back what this client closed last, if there is still time. Its terminal streams
    /// ended: open them again.
    pub fn undo_close(&self) -> Reply<Reopened> {
        const METHOD: &str = "client.undo_close";
        let (sender, reply) = oneshot::channel();
        let mut op = Op::new(self.shared.next_op(), METHOD, json!({}));
        op.reply = Some(sender);
        // In the queue, so it comes after the close it undoes.
        let link = self.shared.link();
        let queued = link.and_then(|link| self.shared.queue(link, op));
        self.spawn(async move {
            queued?;
            parse(METHOD, reply.await.map_err(|_| Error::Closed)??)
        })
    }

    /// What the block is and can do.
    pub fn describe_block(&self, session: &SessionId, block: &BlockId) -> Reply<BlockDetails> {
        let shared = self.shared.clone();
        let session = session.clone();
        let block = block.clone();
        self.spawn(async move {
            let block = shared.real_id(block.as_str()).await?;
            let payload = json!({"session_id": session, "block_id": block});
            let answer = shared.call("session.describe_block", &payload).await?;
            parse("session.describe_block", answer.payload)
        })
    }

    /// The programs that run in the terminal now. Ask it before closing.
    pub fn processes(&self, session: &SessionId, block: &BlockId) -> Reply<Processes> {
        self.ask_block(session, block, "process", json!({}))
    }

    /// What the programs of the terminal report now. The state has the same, from events.
    pub fn program_status(&self, session: &SessionId, block: &BlockId) -> Reply<Vec<Program>> {
        #[derive(Deserialize)]
        struct Status {
            #[serde(default, deserialize_with = "or_default")]
            records: Vec<Program>,
        }
        let status = self.ask_block::<Status>(session, block, "program_status", json!({}));
        self.spawn(async move { Ok(status.await?.records) })
    }

    pub fn terminal_size(&self, session: &SessionId, block: &BlockId) -> Reply<CurrentSize> {
        self.ask_block(session, block, "size", json!({}))
    }

    /// The text of the scrollback and the screen, without trailing spaces.
    pub fn text(&self, session: &SessionId, block: &BlockId) -> Reply<String> {
        #[derive(Deserialize)]
        struct Format {
            content: String,
        }
        let format = self.ask_block::<Format>(session, block, "format", json!({"trim": true}));
        self.spawn(async move { Ok(format.await?.content) })
    }
}

/// A key that makes a request safe to send twice. It only has to differ from the other ones of
/// this user, for a short time.
pub(crate) fn idempotency_key() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let nanos = now.unwrap_or(Duration::ZERO).as_nanos();
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("dinorex-{}-{nanos}-{number}", std::process::id())
}

/// Reads the result of a method. The error does not quote it.
pub(crate) fn parse<T: for<'de> Deserialize<'de>>(method: &str, payload: Value) -> Result<T> {
    T::deserialize(payload).map_err(|_| Error::BadAnswer {
        method: method.to_owned(),
    })
}
