//! The right to open a data connection, for one use and a short time.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::oneshot;

use super::frames::{self, TERMINAL_PROTOCOL};
use crate::calls::parse;
use crate::ids::*;
use crate::outbox::Op;
use crate::shared::Shared;
use crate::view::TERMINAL_CREATOR;
use crate::{Error, Result};

/// The output of a terminal, among the data of its block.
const OUTPUT: &str = "terminal";
/// A ticket that is this close to its end can come too late.
const MARGIN: Duration = Duration::from_secs(2);

/// Asks for a ticket. Returns the first message of the connection.
pub(super) async fn ask(
    shared: &Shared,
    session: &SessionId,
    block: &str,
    data: &str,
    protocol: &str,
) -> Result<Vec<u8>> {
    #[derive(Deserialize)]
    struct Answer {
        ticket: String,
    }
    const METHOD: &str = "data.connect";
    let request = json!({
        "session_id": session,
        "block_id": block,
        "data_ref_id": data,
        "subprotocol": protocol,
    });
    // In the queue, so that it comes after the move that brings the block to this session.
    let (sender, answer) = oneshot::channel();
    let mut op = Op::new(shared.next_op(), METHOD, request);
    op.reply = Some(sender);
    shared.queue(shared.link()?, op)?;
    let answer = answer.await.map_err(|_| Error::Closed)??;
    let answer: Answer = parse(METHOD, answer)?;
    frames::hello(&answer.ticket).ok_or(Error::BadAnswer {
        method: METHOD.into(),
    })
}

/// The same for the output of a terminal.
pub(super) async fn ask_output(
    shared: &Shared,
    session: &SessionId,
    block: &str,
) -> Result<Vec<u8>> {
    ask(shared, session, block, OUTPUT, TERMINAL_PROTOCOL).await
}

/// What the first call of a connection asks: a ticket for each terminal on screen. It saves the
/// time of another call.
pub(crate) fn wanted() -> Value {
    json!([{
        "creator_name": TERMINAL_CREATOR,
        "data_ref_id": OUTPUT,
        "subprotocol": TERMINAL_PROTOCOL,
    }])
}

#[derive(Debug, Deserialize)]
pub(crate) struct Given {
    session_id: SessionId,
    block_id: BlockId,
    ticket: String,
    expires_in_ms: u64,
}

/// The tickets that came with the first call, until a terminal takes them.
#[derive(Debug, Default)]
pub(crate) struct Tickets(HashMap<(SessionId, BlockId), (Vec<u8>, Instant)>);

impl Tickets {
    /// Forgets the ones of the connection before.
    pub fn replace(&mut self, given: Vec<Given>) {
        self.0.clear();
        let now = Instant::now();
        for given in given {
            if let Some(hello) = frames::hello(&given.ticket) {
                let end = now + Duration::from_millis(given.expires_in_ms);
                self.0
                    .insert((given.session_id, given.block_id), (hello, end));
            }
        }
    }

    pub fn take(&mut self, session: &SessionId, block: &str) -> Option<Vec<u8>> {
        let place = (session.clone(), BlockId::new(block));
        let (hello, end) = self.0.remove(&place)?;
        (Instant::now() + MARGIN < end).then_some(hello)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given(block: &str, expires_in_ms: u64) -> Given {
        Given {
            session_id: SessionId::new("s"),
            block_id: BlockId::new(block),
            ticket: "AAECAwQFBgcICQoLDA0ODw".into(),
            expires_in_ms,
        }
    }

    #[test]
    fn a_ticket_works_once_and_not_for_long() {
        let mut tickets = Tickets::default();
        let here = &SessionId::new("s");
        tickets.replace(vec![given("a", 30_000), given("old", 1000)]);
        // The block moved to another session since.
        assert!(tickets.take(&SessionId::new("other"), "a").is_none());
        assert!(tickets.take(here, "a").is_some());
        assert!(tickets.take(here, "a").is_none());
        assert!(tickets.take(here, "old").is_none());
        tickets.replace(vec![given("b", 30_000)]);
        tickets.replace(Vec::new());
        assert!(tickets.take(here, "b").is_none());
    }
}
