//! The connections that carry files, tunnels and sound: bytes in both directions. An empty
//! message means that its sender has no more to say.

use std::time::Duration;

use bytes::Bytes;
use futures_util::{FutureExt, SinkExt, StreamExt};
use tokio::sync::watch;
use tokio::time::{Instant, timeout, timeout_at};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig};

use crate::ids::*;
use crate::shared::{Link, Shared};
use crate::socket::{self, MAX_SILENCE, OPEN_TIMEOUT, PING_EVERY, Socket};
use crate::terminal::{frames, ticket};
use crate::{Error, Result};

pub(crate) const BYTES_PROTOCOL: &str = "rex.data.bytes.v1";
/// The size of the messages we send. The server sends the same at most.
pub(crate) const PART: usize = 64 * 1024;
/// The largest message we take, for a server that sends larger parts one day.
const LARGEST: usize = 4 * PART;

pub(crate) struct Data {
    pub socket: Socket,
    /// A quiet connection gets a ping this often. After a few without an answer, it is lost,
    /// unless `control` says that the server is only slow.
    pub ping_every: Duration,
    /// `None`: a silence is enough.
    pub control: Option<Links>,
    next_ping: Instant,
    unanswered: u32,
}

/// The control connection. It counts as changed once it is not the one of the start any more.
pub(crate) type Links = watch::Receiver<Option<Link>>;

/// Whether the server is still there. It has its own time limits, and only answers a ping when its
/// disk or a program took what came before.
pub(crate) fn is_there(control: &Option<Links>) -> bool {
    control
        .as_ref()
        .is_some_and(|links| matches!(links.has_changed(), Ok(false)))
}

#[derive(Debug, PartialEq)]
pub(crate) enum Received {
    Part(Bytes),
    /// The server has no more to say. It can still listen.
    End,
    /// All is done, on both sides.
    Closed,
}

impl Data {
    pub fn new(socket: Socket, ping_every: Duration, control: Option<Links>) -> Self {
        Data {
            socket,
            ping_every,
            control,
            next_ping: Instant::now() + ping_every,
            unanswered: 0,
        }
    }

    /// For what must not go on in a silence, whatever its reason.
    pub fn be_strict(&mut self, ping_every: Duration) {
        self.control = None;
        self.ping_every = ping_every;
        self.next_ping = Instant::now() + ping_every;
    }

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
        let control = shared.link.subscribe();
        let limits = WebSocketConfig::default()
            .max_message_size(Some(LARGEST))
            .max_frame_size(Some(LARGEST));
        let mut socket = socket::open(&shared.socket, "/api/data", protocol, limits).await?;
        let sent = socket.send(Message::binary(hello)).await;
        sent.map_err(|_| Error::ConnectionLost)?;
        let reply = timeout(OPEN_TIMEOUT, socket.next()).await;
        let Ok(Some(Ok(Message::Binary(frame)))) = reply else {
            return Err(Error::ConnectionLost);
        };
        match frames::parse_reply(&frame) {
            Some(frames::Reply::Welcome { .. }) => Ok(Data::new(socket, PING_EVERY, Some(control))),
            Some(frames::Reply::Rejected(reason)) => {
                Err(Error::Stopped(format!("it refused the stream ({reason})")))
            }
            None => Err(Error::Stopped("its welcome cannot be read".into())),
        }
    }

    /// Sends a part, once the server has room for it. When the server stopped listening, the
    /// error says why.
    pub async fn send(&mut self, part: Bytes) -> Result<()> {
        // The server also sends pings, and leaves when nobody answers them. Reading answers.
        while let Some(message) = self.socket.next().now_or_never() {
            self.heard();
            if let Some(Received::Closed) = read(message).transpose()? {
                return Err(Error::ConnectionLost);
            }
        }
        if Instant::now() >= self.next_ping {
            self.ping().await?;
        }
        if self.write(Message::Binary(part)).await? {
            return Ok(());
        }
        // Its reason came before the end of the connection.
        while self.next().await? != Received::Closed {}
        Err(Error::ConnectionLost)
    }

    /// Says that there is no more to send, then waits until the server has done its part.
    pub async fn finish(mut self) -> Result<()> {
        self.send(Bytes::new()).await?;
        while self.next().await? != Received::Closed {}
        Ok(())
    }

    /// The next thing that the server says. The wait can be given up and started again: the
    /// silence counts from one to the next.
    pub async fn next(&mut self) -> Result<Received> {
        loop {
            let Ok(message) = timeout_at(self.next_ping, self.socket.next()).await else {
                self.ping().await?;
                continue;
            };
            self.heard();
            if let Some(received) = read(message) {
                return received;
            }
        }
    }

    fn heard(&mut self) {
        self.unanswered = 0;
        self.next_ping = Instant::now() + self.ping_every;
    }

    async fn ping(&mut self) -> Result<()> {
        self.unanswered += 1;
        self.next_ping = Instant::now() + self.ping_every;
        let is_lost = self.unanswered > MAX_SILENCE && !is_there(&self.control);
        if is_lost || !self.write(Message::Ping(Bytes::new())).await? {
            return Err(Error::ConnectionLost);
        }
        Ok(())
    }

    /// Returns false when the connection is closed. One that has no room for all this time is lost
    /// too, unless the server is only slow.
    async fn write(&mut self, message: Message) -> Result<bool> {
        let patience = self.ping_every * (MAX_SILENCE + 1);
        let mut sending = self.socket.send(message);
        loop {
            match timeout(patience, &mut sending).await {
                Ok(sent) => return Ok(sent.is_ok()),
                Err(_) if is_there(&self.control) => {}
                Err(_) => return Err(Error::ConnectionLost),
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

#[cfg(test)]
pub(crate) mod tests {
    use tokio::net::UnixStream;
    use tokio_tungstenite::WebSocketStream;
    use tokio_tungstenite::tungstenite::protocol::Role;

    use super::*;

    /// A stream, and the server at its other end.
    pub async fn pair(ping_every: Duration) -> (Data, Socket) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let client = WebSocketStream::from_raw_socket(ours, Role::Client, None).await;
        let server = WebSocketStream::from_raw_socket(theirs, Role::Server, None).await;
        (Data::new(client, ping_every, None), server)
    }

    const OFTEN: Duration = Duration::from_millis(20);
    const SOON: Duration = Duration::from_secs(5);

    #[tokio::test]
    async fn a_server_that_does_not_read_is_lost() {
        let (mut data, _silent) = pair(OFTEN).await;
        let sending = async {
            loop {
                data.send(vec![0; PART].into()).await?;
            }
        };
        let ended: Result<()> = timeout(SOON, sending).await.unwrap();
        assert_eq!(ended, Err(Error::ConnectionLost));
    }

    #[tokio::test]
    async fn a_slow_server_is_not_lost_while_its_control_connection_is_there() {
        for says_all in [false, true] {
            let (mut data, _slow) = pair(OFTEN).await;
            let (link, control) = watch::channel(None);
            data.control = Some(control);
            let copy = async {
                // Until there is no room, or only a small file.
                if !says_all {
                    loop {
                        data.send(vec![0; PART].into()).await?;
                    }
                }
                data.finish().await
            };
            tokio::pin!(copy);
            assert!(timeout(OFTEN * 20, &mut copy).await.is_err(), "{says_all}");
            link.send_replace(None);
            let ended = timeout(SOON, copy).await.unwrap();
            assert_eq!(ended, Err(Error::ConnectionLost));
        }
    }

    #[tokio::test]
    async fn the_silence_counts_when_the_wait_starts_again() {
        let (mut data, _silent) = pair(OFTEN).await;
        let waiting = async {
            loop {
                // As a microphone does, which has something to send every few milliseconds.
                if let Ok(received) = timeout(OFTEN / 4, data.next()).await {
                    return received;
                }
                data.send(Bytes::from_static(b"x")).await?;
            }
        };
        let ended = timeout(SOON, waiting).await.unwrap();
        assert_eq!(ended, Err(Error::ConnectionLost));
    }

    #[tokio::test]
    async fn pings_are_answered_while_sending() {
        let (mut data, mut server) = pair(SOON).await;
        server.send(Message::Ping(Bytes::new())).await.unwrap();
        let mut sending = tokio::time::interval(OFTEN);
        let answered = async {
            loop {
                tokio::select! {
                    _ = sending.tick() => data.send(Bytes::from_static(b"x")).await.unwrap(),
                    message = server.next() => if message.unwrap().unwrap().is_pong() {
                        return;
                    },
                }
            }
        };
        timeout(SOON, answered).await.unwrap();
    }
}
