//! The connections that carry files, tunnels and sound: bytes in both directions. An empty
//! message means that its sender has no more to say.

use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;

use crate::ids::*;
use crate::shared::Shared;
use crate::socket::{self, MAX_SILENCE, OPEN_TIMEOUT, PING_EVERY, Socket};
use crate::terminal::{frames, ticket};
use crate::{Error, Result};

pub(crate) const BYTES_PROTOCOL: &str = "rex.data.bytes.v1";
/// The size of the messages we send. The server sends the same at most.
pub(crate) const PART: usize = 64 * 1024;

pub(crate) struct Data(pub Socket);

#[derive(Debug, PartialEq)]
pub(crate) enum Received {
    Part(Bytes),
    /// The server has no more to say. It can still listen.
    End,
    /// All is done, on both sides.
    Closed,
}

impl Data {
    /// Opens one of the streams of a block.
    pub async fn open(
        shared: &Shared,
        session: &SessionId,
        block: &BlockId,
        data: &str,
        protocol: &'static str,
    ) -> Result<Data> {
        let hello = ticket::ask(shared, session, block.as_str(), data, protocol).await?;
        Self::greet(shared, hello, protocol).await
    }

    /// Opens the stream for which a method of the block gave a ticket.
    pub async fn with_ticket(shared: &Shared, ticket: &str) -> Result<Data> {
        let hello = frames::hello(ticket).ok_or(Error::BadAnswer {
            method: "ticket".into(),
        })?;
        Self::greet(shared, hello, BYTES_PROTOCOL).await
    }

    async fn greet(shared: &Shared, hello: Vec<u8>, protocol: &'static str) -> Result<Data> {
        let mut socket = socket::open(&shared.socket, "/api/data", protocol).await?;
        let sent = socket.send(Message::binary(hello)).await;
        sent.map_err(|_| Error::ConnectionLost)?;
        let reply = timeout(OPEN_TIMEOUT, socket.next()).await;
        let Ok(Some(Ok(Message::Binary(frame)))) = reply else {
            return Err(Error::ConnectionLost);
        };
        match frames::parse_reply(&frame) {
            Some(frames::Reply::Welcome { .. }) => Ok(Data(socket)),
            Some(frames::Reply::Rejected(reason)) => {
                Err(Error::Stopped(format!("it refused the stream ({reason})")))
            }
            None => Err(Error::Stopped("its welcome cannot be read".into())),
        }
    }

    /// Sends a part, once the server has room for it. When the server stopped listening, the
    /// error says why.
    pub async fn send(&mut self, part: Bytes) -> Result<()> {
        if self.0.send(Message::Binary(part)).await.is_ok() {
            return Ok(());
        }
        // Its reason came before the end of the connection.
        loop {
            match self.next().await? {
                Received::Closed => return Err(Error::ConnectionLost),
                Received::Part(_) | Received::End => {}
            }
        }
    }

    /// Says that there is no more to send, then waits until the server has done its part.
    pub async fn finish(mut self) -> Result<()> {
        self.send(Bytes::new()).await?;
        while self.next().await? != Received::Closed {}
        Ok(())
    }

    pub async fn next(&mut self) -> Result<Received> {
        let mut silence = 0;
        loop {
            let Ok(message) = timeout(PING_EVERY, self.0.next()).await else {
                silence += 1;
                let ping = Message::Ping(Bytes::new());
                if silence > MAX_SILENCE || self.0.send(ping).await.is_err() {
                    return Err(Error::ConnectionLost);
                }
                continue;
            };
            silence = 0;
            if let Some(received) = read(message) {
                return received;
            }
        }
    }
}

/// `None` for a message that has nothing for the caller.
pub(crate) fn read(
    message: Option<Result<Message, tokio_tungstenite::tungstenite::Error>>,
) -> Option<Result<Received>> {
    Some(match message {
        Some(Ok(Message::Binary(part))) if part.is_empty() => Ok(Received::End),
        Some(Ok(Message::Binary(part))) => Ok(Received::Part(part)),
        Some(Ok(Message::Close(frame))) => closed(frame),
        Some(Ok(_)) => return None,
        Some(Err(_)) | None => Err(Error::ConnectionLost),
    })
}

fn closed(frame: Option<CloseFrame>) -> Result<Received> {
    let why = match frame.map(|frame| u16::from(frame.code)) {
        Some(1000) => return Ok(Received::Closed),
        None => return Err(Error::ConnectionLost),
        Some(1001) => "the other end went away",
        Some(1008) => "this block has no such stream",
        Some(1011) => "it could not read or write a file",
        Some(4000) => "its block was closed",
        // Seen when another client takes a microphone or a speaker.
        Some(4257) => "another device took it over",
        Some(4006) => "it did not accept the content",
        Some(code) => return Err(Error::Stopped(format!("code {code}"))),
    };
    Err(Error::Stopped(why.into()))
}
