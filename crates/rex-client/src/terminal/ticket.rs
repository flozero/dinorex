//! The right to open a data connection, for one use and a short time.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};

use super::frames::{self, TERMINAL_PROTOCOL};
use crate::calls::parse;
use crate::control::Control;
use crate::ids::*;
use crate::view::TERMINAL_CREATOR;
use crate::{Error, Result};

/// The output of a terminal, among the data of its block.
const OUTPUT: &str = "terminal";
/// A ticket that is this close to its end can come too late.
const MARGIN: Duration = Duration::from_secs(2);

/// Asks for a ticket. Returns the first message of the connection.
pub(super) async fn ask(
    control: &Control,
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
    let answer = control.call(METHOD, &request).await?;
    let answer: Answer = parse(METHOD, answer.payload)?;
    frames::hello(&answer.ticket).ok_or(Error::BadAnswer {
        method: METHOD.into(),
    })
}

/// The same for the output of a terminal.
pub(super) async fn ask_output(
    control: &Control,
    session: &SessionId,
    block: &str,
) -> Result<Vec<u8>> {
    ask(control, session, block, OUTPUT, TERMINAL_PROTOCOL).await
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
    block_id: BlockId,
    ticket: String,
    expires_in_ms: u64,
}

/// The tickets that came with the first call, until a terminal takes them.
#[derive(Debug, Default)]
pub(crate) struct Tickets(HashMap<BlockId, (Vec<u8>, Instant)>);

impl Tickets {
    /// Forgets the ones of the connection before.
    pub fn replace(&mut self, given: Vec<Given>) {
        self.0.clear();
        let now = Instant::now();
        for given in given {
            if let Some(hello) = frames::hello(&given.ticket) {
                let end = now + Duration::from_millis(given.expires_in_ms);
                self.0.insert(given.block_id, (hello, end));
            }
        }
    }

    pub fn take(&mut self, block: &str) -> Option<Vec<u8>> {
        let (hello, end) = self.0.remove(&BlockId::new(block))?;
        (Instant::now() + MARGIN < end).then_some(hello)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given(block: &str, expires_in_ms: u64) -> Given {
        Given {
            block_id: BlockId::new(block),
            ticket: "AAECAwQFBgcICQoLDA0ODw".into(),
            expires_in_ms,
        }
    }

    #[test]
    fn a_ticket_works_once_and_not_for_long() {
        let mut tickets = Tickets::default();
        tickets.replace(vec![given("a", 30_000), given("old", 1000)]);
        assert!(tickets.take("a").is_some());
        assert!(tickets.take("a").is_none());
        assert!(tickets.take("old").is_none());
        tickets.replace(vec![given("b", 30_000)]);
        tickets.replace(Vec::new());
        assert!(tickets.take("b").is_none());
    }
}
