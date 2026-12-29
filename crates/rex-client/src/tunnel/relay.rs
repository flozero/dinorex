//! One connection through the tunnel.

use bytes::{BufMut, Bytes, BytesMut};
use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio_tungstenite::tungstenite::Message;

use super::local::Stream;
use crate::data::{self, Data, PART, Received};
use crate::{Error, Result};

/// Carries bytes both ways until both sides have no more to say. Each direction waits for its
/// own reader, so one that is full does not stop the other.
///
/// When it fails, or is dropped, both sides see a broken connection, and not a normal end: what
/// was cut must not look complete.
pub(super) async fn relay(data: Data, stream: Stream) -> Result<()> {
    match stream {
        Stream::Tcp(mut stream) => {
            // Until the end, closing it is a reset.
            stream.set_zero_linger()?;
            let ended = carry(data, &mut stream).await?;
            if ended == Ended::Whole {
                let linger = rustix::net::sockopt::set_socket_linger(&stream, None);
                linger.map_err(std::io::Error::from)?;
            }
            Ok(())
        }
        Stream::Unix(mut stream) => carry(data, &mut stream).await.map(|_| ()),
    }
}

#[derive(PartialEq)]
enum Ended {
    Whole,
    /// The program broke its connection. That is not a fault of the tunnel.
    ProgramLeft,
}

async fn carry<S: AsyncRead + AsyncWrite + Unpin>(data: Data, stream: &mut S) -> Result<Ended> {
    let (mut to_server, mut from_server) = data.0.split();
    let (mut reader, mut writer) = tokio::io::split(stream);
    // `None` as an error: the program left.
    let up = async {
        let mut buffer = BytesMut::new();
        loop {
            buffer.reserve(PART);
            let count = reader.read_buf(&mut (&mut buffer).limit(PART)).await;
            // An empty message says that this side has no more to say.
            let part = match count.map_err(|_| None)? {
                0 => Bytes::new(),
                _ => buffer.split().freeze(),
            };
            let is_end = part.is_empty();
            let sent = to_server.send(Message::Binary(part)).await;
            // The other direction knows why the server left.
            if sent.is_err() || is_end {
                return Ok::<(), Option<Error>>(());
            }
        }
    };
    let down = async {
        loop {
            match data::read(from_server.next().await) {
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
    match tokio::try_join!(up, down) {
        Err(Some(error)) => Err(error),
        Err(None) => Ok(Ended::ProgramLeft),
        Ok(_) => Ok(Ended::Whole),
    }
}
