//! Keeps one terminal stream going across lost connections.

use std::sync::Arc;

use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use tokio::time::{Instant, sleep, timeout};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

use super::TerminalOutput;
use super::decoder::Decoder;
use super::frames::{self, ALREADY_OPEN, Reply, TERMINAL_PROTOCOL};
use super::readers::{Change, Readers};
use super::ticket;
use crate::backoff::Backoff;
use crate::ids::*;
use crate::shared::{Shared, lock};
use crate::socket::{self, MAX_SILENCE, OPEN_TIMEOUT, PING_EVERY, Socket};
use crate::{Error, Result, traffic};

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
        waits: Backoff::new(shared.waits),
        shared,
        session,
        block,
        place: None,
        is_taken: false,
        failures: 0,
        avoids_peer: false,
        is_here: false,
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
    /// The server has not seen yet that our last stream of this terminal ended.
    is_taken: bool,
    /// The straight way to the host of the terminal has just failed.
    avoids_peer: bool,
    /// The last connection was with the server of this computer.
    is_here: bool,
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
                    let start = Instant::now();
                    let stop = self.pump(socket, readers).await;
                    self.waits.connected_for(start.elapsed(), self.is_here);
                    stop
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
            // Nothing was lost when it only has to wait for its turn.
            if !told && !self.is_taken {
                readers.send(TerminalOutput::Reconnecting).await;
                told = true;
            }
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
        self.is_taken = false;
        let hello = match &self.place {
            Some(place) => frames::resume(&place.token, place.received),
            None => self.ticket().await?,
        };
        let mut socket = self.connect().await?;
        let sent = socket.send(Message::binary(hello)).await;
        sent.map_err(|_| Error::ConnectionLost)?;
        let reply = timeout(OPEN_TIMEOUT, socket.next()).await;
        let Ok(Some(Ok(Message::Binary(frame)))) = reply else {
            return Err(Error::ConnectionLost);
        };
        match frames::parse_reply(&frame) {
            Some(Reply::Welcome { token, nonce }) => {
                self.avoids_peer = false;
                let place = self.place.get_or_insert_with(|| Place {
                    token,
                    received: 0,
                    decoder: Decoder::new(nonce),
                });
                place.token = token;
                Ok(socket)
            }
            Some(Reply::Rejected(ALREADY_OPEN)) => {
                self.is_taken = true;
                // The way is good: it only has to wait for its turn.
                self.avoids_peer = false;
                Err(Error::Stream("the terminal is already open".into()))
            }
            Some(Reply::Rejected(reason)) => {
                Err(Error::Stream(format!("refused, reason {reason}")))
            }
            None => Err(Error::Stream("unreadable welcome".into())),
        }
    }

    /// Straight to the host of the terminal when another client is connected to it, else through
    /// the server.
    async fn connect(&mut self) -> Result<Socket> {
        let shared = &self.shared;
        let block = shared.real_id(self.block.as_str()).await?;
        let limits = Default::default();
        match shared.peers.way_to(&block, shared) {
            Some(way) if !self.avoids_peer => {
                // Until it answers.
                self.avoids_peer = true;
                self.is_here = false;
                socket::open(&way, "/api/data", TERMINAL_PROTOCOL, limits).await
            }
            _ => {
                self.is_here = shared.same_computer;
                shared.open_data(TERMINAL_PROTOCOL, limits).await
            }
        }
    }

    /// The right to open a new stream. Waits for the control connection.
    async fn ticket(&self) -> Result<Vec<u8>> {
        let block = self.shared.real_id(self.block.as_str()).await?;
        self.shared.wait_link().await?;
        let ready = lock(&self.shared.tickets).take(&self.session, &block);
        match ready {
            Some(hello) => Ok(hello),
            None => ticket::ask_output(&self.shared, &self.session, &block).await,
        }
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
        traffic::received(data.len());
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
