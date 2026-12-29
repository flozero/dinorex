//! Pastes that are too large for an input. The server takes them as a file that was dropped, and
//! gives them to the program in one piece.

use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::json;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

use super::ticket;
use crate::calls::parse;
use crate::ids::*;
use crate::rex::{Reply, Rex};
use crate::shared::{RETRY_TIMEOUT, Shared};
use crate::socket;
use crate::view::or_default;
use crate::{Error, Result};

const BYTES_PROTOCOL: &str = "rex.data.bytes.v1";
/// The size of the messages that carry the text.
const PART: usize = 64 * 1024;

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
        let (shared, session, block) = (self.shared.clone(), session.clone(), block.clone());
        self.spawn(async move {
            let block = BlockId(shared.real_id(block.as_str()).await?);
            let sending = send(&shared, &session, &block, text);
            let sent = timeout(RETRY_TIMEOUT, sending).await;
            sent.unwrap_or(Err(Error::Timeout {
                method: "drop".into(),
            }))
        })
    }
}

async fn send(shared: &Shared, session: &SessionId, block: &BlockId, text: String) -> Result<()> {
    #[derive(Deserialize)]
    struct Dropped {
        #[serde(default, deserialize_with = "or_default")]
        send: Vec<Wanted>,
    }
    #[derive(Deserialize)]
    struct Wanted {
        #[serde(rename = "ref")]
        data: String,
    }
    let item = json!({"kind": "data", "mime": "text/plain", "size": text.len()});
    let answer = shared
        .call_block(session, block, "drop", json!({ "items": [item] }))
        .await?;
    let dropped: Dropped = parse("drop", answer.payload)?;
    for wanted in dropped.send {
        let data = wanted.data.as_str();
        let hello = ticket::ask(shared, session, block.as_str(), data, BYTES_PROTOCOL).await?;
        upload(shared, hello, &text).await?;
    }
    Ok(())
}

async fn upload(shared: &Shared, hello: Vec<u8>, text: &str) -> Result<()> {
    let mut socket = socket::open(&shared.socket, "/api/data", BYTES_PROTOCOL).await?;
    let mut parts = vec![hello.into()];
    let file = Bytes::from(tar(text.as_bytes()));
    for start in (0..file.len()).step_by(PART) {
        parts.push(file.slice(start..file.len().min(start + PART)));
    }
    // An empty message says that this is all.
    parts.push(Bytes::new());
    for part in parts {
        let sent = socket.send(Message::Binary(part)).await;
        sent.map_err(|_| Error::ConnectionLost)?;
    }
    while let Some(Ok(message)) = socket.next().await {
        let Message::Close(frame) = message else {
            continue;
        };
        return match frame.map(|frame| frame.code) {
            Some(CloseCode::Normal) => Ok(()),
            code => Err(Error::Stream(format!("the paste ended with {code:?}"))),
        };
    }
    Err(Error::ConnectionLost)
}

/// A tar archive with this as its only file.
fn tar(content: &[u8]) -> Vec<u8> {
    const BLOCK: usize = 512;
    let mut header = [0; BLOCK];
    let mut write = |at: usize, text: &str| {
        header[at..at + text.len()].copy_from_slice(text.as_bytes());
    };
    write(0, "paste");
    write(100, "0000600");
    write(108, "0000000");
    write(116, "0000000");
    write(124, &format!("{:011o}", content.len()));
    write(136, "00000000000");
    // The sum of the header counts its own place as spaces.
    write(148, "        ");
    write(156, "0");
    write(257, "ustar\u{0}00");
    let sum: u32 = header.iter().map(|byte| u32::from(*byte)).sum();
    header[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());

    let mut archive = header.to_vec();
    archive.extend_from_slice(content);
    // Whole blocks, then two empty ones for the end.
    archive.resize((archive.len()).next_multiple_of(BLOCK) + 2 * BLOCK, 0);
    archive
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_archive_is_one_that_tar_reads() {
        let content = "é".repeat(700);
        let archive = tar(content.as_bytes());
        assert_eq!(archive.len(), 512 + 1536 + 1024);
        let path = std::env::temp_dir().join(format!("dinorex-tar-{}", std::process::id()));
        std::fs::write(&path, archive).unwrap();
        let read = std::process::Command::new("tar")
            .args(["--extract", "--to-stdout", "--file"])
            .arg(&path)
            .output();
        std::fs::remove_file(&path).unwrap();
        let read = read.unwrap();
        assert!(read.status.success(), "{read:?}");
        assert_eq!(read.stdout, content.as_bytes());
    }
}
