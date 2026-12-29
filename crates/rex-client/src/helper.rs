//! Blocks without a window, that this client makes for its own work: a copy, a tunnel, a sound.

use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::calls::{idempotency_key, parse};
use crate::control::CALL_TIMEOUT;
use crate::ids::*;
use crate::outbox::Op;
use crate::shared::{Shared, block_payload, lock};
use crate::{Error, Result};

/// A block in use. Several helpers can have the same one.
pub(crate) struct Held {
    session: SessionId,
    users: usize,
    /// This client made it, and closes it. Another one is only given back.
    ours: bool,
}

/// Uses a block. The last one that is dropped closes it, or gives it back.
pub(crate) struct Helper {
    pub shared: Arc<Shared>,
    pub session: SessionId,
    pub block: BlockId,
}

impl Helper {
    pub async fn new(
        shared: &Arc<Shared>,
        session: &SessionId,
        flavor: &str,
        options: Value,
    ) -> Result<Helper> {
        #[derive(Deserialize)]
        struct Made {
            block_id: BlockId,
        }
        const METHOD: &str = "session.new_block";
        let request = json!({
            "session_id": session,
            "flavor": flavor,
            "options": options,
            "idempotency_key": idempotency_key(),
        });
        let (made_by, session) = (shared.clone(), session.clone());
        // On its own, so that a caller that leaves now does not leave a block behind.
        let making = shared.runtime.spawn(async move {
            let answer = made_by.call(METHOD, &request).await?;
            let made: Made = parse(METHOD, answer.payload)?;
            Ok(Helper::hold(&made_by, &session, made.block_id, true))
        });
        making.await.map_err(|_| Error::Closed)?
    }

    /// Takes a block that is already there, from any other client.
    pub async fn borrow(
        shared: &Arc<Shared>,
        session: &SessionId,
        block: BlockId,
    ) -> Result<Helper> {
        let request = json!({"session_id": session, "block_ids": [block], "mode": "take"});
        shared.call("session.own_block", &request).await?;
        Ok(Helper::hold(shared, session, block, false))
    }

    fn hold(shared: &Arc<Shared>, session: &SessionId, block: BlockId, ours: bool) -> Helper {
        let mut helpers = lock(&shared.helpers);
        // One that we made stays ours when it is taken again.
        let held = helpers.entry(block.clone()).or_insert_with(|| Held {
            session: session.clone(),
            users: 0,
            ours,
        });
        held.users += 1;
        Helper {
            shared: shared.clone(),
            session: session.clone(),
            block,
        }
    }

    pub async fn call<T>(&self, method: &str, args: Value) -> Result<T>
    where
        T: for<'de> Deserialize<'de>,
    {
        self.call_within(method, args, CALL_TIMEOUT).await
    }

    /// The same, for what can take the server a long time.
    pub async fn call_within<T>(&self, method: &str, args: Value, limit: Duration) -> Result<T>
    where
        T: for<'de> Deserialize<'de>,
    {
        let payload = block_payload(&self.session, &self.block, method, args);
        let link = self.shared.link()?;
        let answer = link.control.send("block.method", &payload)?;
        parse(method, answer.within(limit).await?.payload)
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let mut helpers = lock(&self.shared.helpers);
        // It is not there any more when the client leaves.
        let Some(held) = helpers.get_mut(&self.block) else {
            return;
        };
        held.users -= 1;
        if held.users == 0 {
            // With the lock, so that it cannot be the watcher of the next one.
            lock(&self.shared.watchers).closed(&self.block);
            let giving = give_back(self.shared.clone(), self.block.clone());
            self.shared.runtime.spawn(giving);
        }
    }
}

/// Tries until the server answers: a block outlives a lost connection.
async fn give_back(shared: Arc<Shared>, block: BlockId) {
    while shared.wait_link().await.is_ok() {
        let _taking = shared.taking.lock().await;
        let request = match lock(&shared.helpers).get(&block) {
            Some(held) if held.users == 0 && held.ours => (
                "block.close",
                json!({"session_id": held.session, "block_id": block}),
            ),
            Some(held) if held.users == 0 => (
                "session.disown_block",
                json!({"session_id": held.session, "block_ids": [block]}),
            ),
            // It was taken again.
            _ => return,
        };
        match shared.call(request.0, &request.1).await {
            Err(error) if error.is_connection() || matches!(error, Error::Timeout { .. }) => {}
            _ => {
                lock(&shared.helpers).remove(&block);
                return;
            }
        }
    }
}

/// Closes the ones that are still open, before the client leaves.
pub(crate) fn close_all(shared: &Shared) {
    let Ok(link) = shared.link() else {
        return;
    };
    let helpers: Vec<_> = lock(&shared.helpers).drain().collect();
    for (block, held) in helpers.into_iter().filter(|(_, held)| held.ours) {
        let request = json!({"session_id": held.session, "block_id": block});
        let mut op = Op::new(shared.next_op(), "block.close", request);
        // Nobody waits for it, and nobody has to hear that it failed.
        op.reply = Some(tokio::sync::oneshot::channel().0);
        let _: Result<(), Error> = shared.queue(link.clone(), op);
    }
}
