//! Keeps one terminal stream going across lost connections.

use std::sync::Arc;

use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::oneshot;
use tokio::time::{sleep, timeout};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

use super::TerminalOutput;
use super::decoder::Decoder;
use super::frames::{self, ALREADY_OPEN, Reply, TERMINAL_PROTOCOL};
use super::readers::{Change, Readers};
use crate::backoff::Backoff;
use crate::calls::parse;
use crate::ids::*;
use crate::outbox::Op;
use crate::shared::Shared;
use crate::socket::{self, MAX_SILENCE, OPEN_TIMEOUT, PING_EVERY, Socket};
use crate::{Error, Result};

const BLOCK_CLOSED: u16 = 4000;
/// Failures in a row, without a byte in between, that are tried again. A lost connection
/// is not a failure: it is tried again for as long as it takes.
const MAX_FAILURES: u32 = 6;

pub(super) async fn run(
    shared: Arc<Shared>,
    session: SessionId,
    block: BlockId,
    mut readers: Readers,
) {
    let mut stream = Stream {
        shared,
        session,
        block,
        place: None,
        waits: Backoff::default(),
        failures: 0,
    };
    while let End::Finished(error) = stream.read(&mut readers).await {
        // Someone who came too late to see anything of the stream may need another one: the
        // terminal can be back already.
        if !readers.let_in() {
            readers.finish(TerminalOutput::Ended(error)).await;
            return;
        }
        stream.place = None;
    }
}

struct Stream {
    shared: Arc<Shared>,
    session: SessionId,
    block: BlockId,
    /// Where the stream is. `None`: it must start over.
    place: Option<Place>,
    /// The time between two attempts, whatever ended the last one.
    waits: Backoff,
    /// How many times in a row the server was there and the stream did not work.
    failures: u32,
}

struct Place {
    token: [u8; 16],
    /// Every byte of the stream so far. The server checks it.
    received: u64,
    decoder: Decoder,
}

enum End {
    Finished(Option<Error>),
    /// Nobody reads the output any more.
    ReaderLeft,
}

/// Why one connection of the stream ended.
enum Stop {
    End(End),
    /// Go on from the same place.
    Lost,
    /// Start over with a new ticket.
    StartOver(Error),
    /// The same, for a new reader: all is well.
    Joined,
}

impl Stream {
    async fn read(&mut self, readers: &mut Readers) -> End {
        let shared = self.shared.clone();
        let mut told = false;
        loop {
            let resuming = self.place.is_some();
            let opened = tokio::select! {
                opened = self.open() => opened,
                stop = interrupted(&shared, readers) => match stop {
                    Stop::End(end) => return end,
                    _ => {
                        self.place = None;
                        continue;
                    }
                }
            };
            let stop = match opened {
                Ok(socket) => {
                    if resuming {
                        readers.send(TerminalOutput::Resumed).await;
                    }
                    told = false;
                    self.pump(socket, readers).await
                }
                // The place is still good: the server may only be slow to come back.
                Err(error) if error.is_connection() => Stop::Lost,
                Err(error) if is_final(&error) => Stop::End(End::Finished(Some(error))),
                Err(error) => Stop::StartOver(error),
            };
            if let Stop::Joined = stop {
                self.place = None;
                continue;
            }
            if let Some(end) = self.stopped(stop, resuming) {
                return end;
            }
            if !told {
                readers.send(TerminalOutput::Reconnecting).await;
            }
            told = true;
            tokio::select! {
                _ = sleep(self.waits.next()) => {}
                stop = interrupted(&shared, readers) => match stop {
                    Stop::End(end) => return end,
                    _ => self.place = None,
                }
            }
        }
    }

    /// Prepares the next attempt, or says how the stream ends.
    fn stopped(&mut self, stop: Stop, resuming: bool) -> Option<End> {
        match stop {
            Stop::End(end) => Some(end),
            Stop::Lost | Stop::Joined => None,
            Stop::StartOver(error) => {
                self.place = None;
                // A refused resume is normal after a long cut, or a new server.
                if resuming {
                    return None;
                }
                self.failures += 1;
                (self.failures > MAX_FAILURES).then_some(End::Finished(Some(error)))
            }
        }
    }

    /// Opens a connection and says where to start.
    async fn open(&mut self) -> Result<Socket> {
        let hello = match &self.place {
            Some(place) => frames::resume(&place.token, place.received),
            None => self.ticket().await?,
        };
        let path = &self.shared.socket;
        let mut socket = socket::open(path, "/api/data", TERMINAL_PROTOCOL).await?;
        let sent = socket.send(Message::binary(hello)).await;
        sent.map_err(|_| Error::ConnectionLost)?;
        let reply = timeout(OPEN_TIMEOUT, socket.next()).await;
        let Ok(Some(Ok(Message::Binary(frame)))) = reply else {
            return Err(Error::ConnectionLost);
        };
        match frames::parse_reply(&frame) {
            Some(Reply::Welcome { token, nonce }) => {
                let place = self.place.get_or_insert_with(|| Place {
                    token,
                    received: 0,
                    decoder: Decoder::new(nonce),
                });
                place.token = token;
                Ok(socket)
            }
            // The server has not seen yet that the last reader of this terminal left.
            Some(Reply::Rejected(ALREADY_OPEN)) => {
                Err(Error::Stream("the terminal is already open".into()))
            }
            Some(Reply::Rejected(reason)) => {
                Err(Error::Stream(format!("refused, reason {reason}")))
            }
            None => Err(Error::Stream("unreadable welcome".into())),
        }
    }

    /// Asks for the right to open a new stream. Waits for the control connection.
    async fn ticket(&self) -> Result<Vec<u8>> {
        #[derive(Deserialize)]
        struct Ticket {
            ticket: String,
        }
        const METHOD: &str = "data.connect";
        let block = self.shared.real_id(self.block.as_str()).await?;
        let link = self.shared.wait_link().await?;
        let request = json!({
            "session_id": self.session,
            "block_id": block,
            "data_ref_id": "terminal",
            "subprotocol": TERMINAL_PROTOCOL,
        });
        // In the queue, so that it comes after the move that brings the block to this session.
        let (sender, answer) = oneshot::channel();
        let mut op = Op::new(self.shared.next_op(), METHOD, request);
        op.reply = Some(sender);
        self.shared.queue(link, op)?;
        let answer = answer.await.map_err(|_| Error::Closed)??;
        let ticket: Ticket = parse(METHOD, answer)?;
        frames::hello(&ticket.ticket).ok_or(Error::BadAnswer {
            method: METHOD.into(),
        })
    }

    async fn pump(&mut self, mut socket: Socket, readers: &mut Readers) -> Stop {
        let mut silence = 0;
        loop {
            let message = tokio::select! {
                message = timeout(PING_EVERY, socket.next()) => message,
                stop = interrupted(&self.shared, readers) => {
                    leave(socket).await;
                    return stop;
                }
            };
            let Ok(message) = message else {
                silence += 1;
                let ping = Message::Ping(Bytes::new());
                if silence > MAX_SILENCE || socket.send(ping).await.is_err() {
                    return Stop::Lost;
                }
                continue;
            };
            silence = 0;
            match message {
                Some(Ok(Message::Binary(data))) => {
                    if let Some(stop) = self.receive(data, readers).await {
                        leave(socket).await;
                        return stop;
                    }
                }
                Some(Ok(Message::Close(frame))) => return closed(frame),
                Some(Ok(_)) => {}
                Some(Err(_)) | None => return Stop::Lost,
            }
        }
    }

    async fn receive(&mut self, data: Bytes, readers: &mut Readers) -> Option<Stop> {
        let place = self.place.as_mut()?;
        place.received += data.len() as u64;
        self.waits.reset();
        self.failures = 0;
        let mut parts = Vec::new();
        if let Err(error) = place.decoder.push(data, &mut parts) {
            return Some(Stop::End(End::Finished(Some(error))));
        }
        for part in parts {
            readers.send(part).await;
        }
        None
    }
}

/// Waits until nobody needs the stream any more, or a new reader needs it from its start.
async fn interrupted(shared: &Shared, readers: &mut Readers) -> Stop {
    let mut closing = shared.closing.subscribe();
    tokio::select! {
        change = readers.change() => match change {
            Change::Joined => Stop::Joined,
            Change::AllLeft => Stop::End(End::ReaderLeft),
        },
        _ = closing.wait_for(|closing| *closing) => {
            Stop::End(End::Finished(Some(Error::Closed)))
        }
    }
}

/// Tells the server that the stream is over, so it does not keep it for a resume.
async fn leave(mut socket: Socket) {
    let frame = CloseFrame {
        code: CloseCode::Normal,
        reason: Default::default(),
    };
    let _ = socket.close(Some(frame)).await;
}

fn closed(frame: Option<CloseFrame>) -> Stop {
    let code = frame.map(|frame| u16::from(frame.code));
    match code {
        Some(BLOCK_CLOSED | 1000) => Stop::End(End::Finished(None)),
        // The server stops, or did not hear from us.
        Some(1001) | None => Stop::Lost,
        Some(code) => Stop::StartOver(Error::Stream(format!("closed with {code}"))),
    }
}

/// True when a new ticket will not help: the block is gone, or it has no terminal.
fn is_final(error: &Error) -> bool {
    match error {
        Error::Closed | Error::Unknown(_) | Error::BadAnswer { .. } => true,
        Error::Server { code, .. } => {
            matches!(
                code.as_str(),
                "not_found" | "session_not_found" | "bad_request"
            )
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests;
