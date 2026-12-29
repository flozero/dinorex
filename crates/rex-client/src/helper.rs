//! Blocks without a window, that this client makes for its own work: a copy, a tunnel, a sound.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::calls::{idempotency_key, parse};
use crate::ids::*;
use crate::outbox::Op;
use crate::shared::{Shared, lock};
use crate::{Error, Result};

/// Closes its block when it is dropped, or when the client closes.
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
        let made: Made = parse(METHOD, shared.call(METHOD, &request).await?.payload)?;
        lock(&shared.helpers).insert(made.block_id.clone(), session.clone());
        Ok(Helper {
            shared: shared.clone(),
            session: session.clone(),
            block: made.block_id,
        })
    }

    pub async fn call<T>(&self, method: &str, args: Value) -> Result<T>
    where
        T: for<'de> Deserialize<'de>,
    {
        let shared = &self.shared;
        let answer = shared.call_block(&self.session, &self.block, method, args);
        parse(method, answer.await?.payload)
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let (shared, block) = (self.shared.clone(), self.block.clone());
        let request = json!({"session_id": self.session, "block_id": block});
        self.shared.runtime.spawn(async move {
            // The block outlives a lost connection.
            loop {
                if shared.wait_link().await.is_err() {
                    return;
                }
                match shared.call("block.close", &request).await {
                    Err(error) if error.is_connection() => {}
                    _ => break,
                }
            }
            lock(&shared.helpers).remove(&block);
        });
    }
}

/// Closes the ones that are still open, before the client leaves.
pub(crate) fn close_all(shared: &Shared) {
    let Ok(link) = shared.link() else {
        return;
    };
    for (block, session) in lock(&shared.helpers).drain() {
        let request = json!({"session_id": session, "block_id": block});
        let mut op = Op::new(shared.next_op(), "block.close", request);
        // Nobody waits for it, and nobody has to hear that it failed.
        op.reply = Some(tokio::sync::oneshot::channel().0);
        let _: Result<(), Error> = shared.queue(link.clone(), op);
    }
}
