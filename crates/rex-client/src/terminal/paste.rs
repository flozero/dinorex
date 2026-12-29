//! Pastes that are too large for an input. The server takes them as a text that was dropped, and
//! gives them to the program in one piece.

use serde_json::json;
use tokio::time::timeout;

use crate::ids::*;
use crate::rex::{Reply, Rex};
use crate::shared::RETRY_TIMEOUT;
use crate::{Dropped, Error};

/// What a message holds around the text of a paste: ids and names.
const AROUND_TEXT: usize = 1024;
/// The largest message of the servers known so far.
const USUAL_LIMIT: usize = 1024 * 1024;

impl Rex {
    /// Whether a text goes to the server as an [`Input::Paste`](crate::Input::Paste). A longer one
    /// needs `paste_large`. What counts is its size in the message, where line ends and quotes take
    /// more room.
    pub fn takes_paste(&self, text: &str) -> bool {
        let limit = self.shared.link().map(|link| link.control.max_message());
        let limit = limit.unwrap_or(USUAL_LIMIT);
        json!(text).to_string().len() + AROUND_TEXT <= limit
    }

    /// Pastes a text of any size, up to the limit of the server: 2 MB now. Above it, the error has
    /// the code `refused`. The reply comes when the server has it all: what is typed before that
    /// can arrive first.
    pub fn paste_large(&self, session: &SessionId, block: &BlockId, text: String) -> Reply<()> {
        let sending = self.drop_on(session, block, None, vec![Dropped::Text(text)]);
        self.spawn(async move {
            let sent = timeout(RETRY_TIMEOUT, sending).await;
            sent.unwrap_or(Err(Error::Timeout {
                method: "drop".into(),
            }))
        })
    }
}
