//! One connection through the tunnel.

use std::sync::atomic::{AtomicBool, Ordering};

use bytes::{BufMut, Bytes, BytesMut};
use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::watch;
use tokio::time::{Instant, interval_at, timeout};
use tokio_tungstenite::tungstenite::Message;

use super::local::Stream;
use crate::data::{self, Data, PART, Received};
use crate::shared::Link;
use crate::socket::MAX_SILENCE;
use crate::{Error, Result};

/// The control connection, as it was when this one began.
pub(super) type Links = watch::Receiver<Option<Link>>;

/// Carries bytes both ways until both sides have no more to say. Each direction waits for its
/// own reader, so one that is full does not stop the other.
///
/// When it fails, or is dropped, both sides see a broken connection, and not a normal end: what
/// was cut must not look complete.
pub(super) async fn relay(data: Data, stream: Stream, links: Links) -> Result<()> {
    match stream {
        Stream::Tcp(mut stream) => {
            // Until the end, closing it is a reset.
            stream.set_zero_linger()?;
            let ended = carry(data, &mut stream, links).await?;
            if ended == Ended::Whole {
                let linger = rustix::net::sockopt::set_socket_linger(&stream, None);
                linger.map_err(std::io::Error::from)?;
            }
            Ok(())
        }
        Stream::Unix(mut stream) => carry(data, &mut stream, links).await.map(|_| ()),
    }
}

#[derive(PartialEq)]
enum Ended {
    Whole,
    /// The program broke its connection. That is not a fault of the tunnel.
    ProgramLeft,
}

async fn carry<S: AsyncRead + AsyncWrite + Unpin>(
    data: Data,
    stream: &mut S,
    links: Links,
) -> Result<Ended> {
    let ping_every = data.ping_every;
    let (mut to_server, mut from_server) = data.socket.split();
    let (mut reader, mut writer) = tokio::io::split(stream);
    // The server takes no more for now, so it cannot answer a ping.
    let is_full = AtomicBool::new(false);
    // Ends only when the program left.
    let up = async {
        let mut buffer = BytesMut::new();
        let mut pings = interval_at(Instant::now() + ping_every, ping_every);
        let mut has_more = true;
        loop {
            buffer.reserve(PART);
            let mut room = (&mut buffer).limit(PART);
            let message = tokio::select! {
                count = reader.read_buf(&mut room), if has_more => {
                    let Ok(count) = count else {
                        return;
                    };
                    // An empty message says that this side has no more to say.
                    has_more = count > 0;
                    Message::Binary(buffer.split().freeze())
                }
                _ = pings.tick() => Message::Ping(Bytes::new()),
            };
            is_full.store(true, Ordering::Relaxed);
            let sent = to_server.send(message).await;
            is_full.store(false, Ordering::Relaxed);
            if sent.is_err() {
                // The other direction knows why the server left.
                std::future::pending::<()>().await;
            }
        }
    };
    // `None` as an error: the program left.
    let down = async {
        let mut silence = 0;
        loop {
            let Ok(message) = timeout(ping_every, from_server.next()).await else {
                silence += 1;
                // The program at the other end can take all its time to read. The server is still
                // there as long as its control connection is.
                let may_wait =
                    is_full.load(Ordering::Relaxed) && matches!(links.has_changed(), Ok(false));
                if silence > MAX_SILENCE && !may_wait {
                    return Err(Some(Error::ConnectionLost));
                }
                continue;
            };
            silence = 0;
            match data::read(message) {
                Some(Ok(Received::Part(part))) => {
                    writer.write_all(&part).await.map_err(|_| None)?;
                }
                Some(Ok(Received::End)) => {
                    // The program can have left already.
                    let _ = writer.shutdown().await;
                }
                Some(Ok(Received::Closed)) => return Ok(()),
                Some(Err(error)) => return Err(Some(error)),
                None => {}
            }
        }
    };
    let ended = tokio::select! {
        _ = up => Err(None),
        ended = down => ended,
    };
    match ended {
        Err(Some(error)) => Err(error),
        Err(None) => Ok(Ended::ProgramLeft),
        Ok(()) => Ok(Ended::Whole),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::io::DuplexStream;

    use super::*;
    use crate::data::tests::pair;
    use crate::socket::Socket;

    const OFTEN: Duration = Duration::from_millis(20);
    const SOON: Duration = Duration::from_secs(5);

    struct Test {
        /// The program at our end.
        program: DuplexStream,
        server: Socket,
        links: watch::Sender<Option<Link>>,
        relay: tokio::task::JoinHandle<Result<bool>>,
    }

    async fn start() -> Test {
        let (data, server) = pair(OFTEN).await;
        let (program, mut stream) = tokio::io::duplex(PART);
        let (links, follow) = watch::channel(None);
        let relay = tokio::spawn(async move {
            let ended = carry(data, &mut stream, follow).await;
            ended.map(|ended| ended == Ended::Whole)
        });
        Test {
            program,
            server,
            links,
            relay,
        }
    }

    #[tokio::test]
    async fn a_quiet_connection_lives_as_long_as_the_server_answers() {
        let mut test = start().await;
        let answering = timeout(OFTEN * 10, async {
            while test.server.next().await.is_some() {}
        });
        assert!(answering.await.is_err());
        assert!(!test.relay.is_finished());
        // Now it does not answer any more.
        let ended = timeout(SOON, test.relay).await.unwrap().unwrap();
        assert_eq!(ended, Err(Error::ConnectionLost));
    }

    #[tokio::test]
    async fn a_program_may_wait_for_the_other_one_while_the_server_is_there() {
        let mut test = start().await;
        let filling = async { while test.program.write_all(&[0; PART]).await.is_ok() {} };
        assert!(timeout(OFTEN * 10, filling).await.is_err());
        assert!(!test.relay.is_finished());
        test.links.send_replace(None);
        let ended = timeout(SOON, test.relay).await.unwrap().unwrap();
        assert_eq!(ended, Err(Error::ConnectionLost));
    }

    #[tokio::test]
    async fn each_side_ends_alone() {
        let mut test = start().await;
        test.program.write_all(b"question").await.unwrap();
        test.program.shutdown().await.unwrap();
        let mut said = Vec::new();
        loop {
            match test.server.next().await.unwrap().unwrap() {
                Message::Binary(part) if part.is_empty() => break,
                Message::Binary(part) => said.extend(part),
                _ => {}
            }
        }
        assert_eq!(said, b"question");
        for part in ["answer", ""] {
            test.server.send(Message::binary(part)).await.unwrap();
        }
        let mut answer = String::new();
        test.program.read_to_string(&mut answer).await.unwrap();
        assert_eq!(answer, "answer");
        let normal = tokio_tungstenite::tungstenite::protocol::CloseFrame {
            code: 1000.into(),
            reason: Default::default(),
        };
        test.server.close(Some(normal)).await.unwrap();
        assert_eq!(timeout(SOON, test.relay).await.unwrap().unwrap(), Ok(true));
    }
}
