//! One control connection: requests out, answers and events in.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::{Instant, sleep_until, timeout};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

use crate::hello::{Hello, Welcome};
use crate::shared::Shared;
use crate::socket::{MAX_SILENCE, OPEN_TIMEOUT, PING_EVERY, Socket};
use crate::{Error, Result, traffic};

pub(crate) const CALL_TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) type Events = mpsc::UnboundedReceiver<Numbered>;

/// Sends requests on one connection.
#[derive(Clone)]
pub(crate) struct Control {
    /// `None` closes the connection.
    requests: mpsc::UnboundedSender<Option<Request>>,
    /// Fails once the connection has ended.
    open: watch::Receiver<()>,
    next_id: Arc<AtomicU64>,
    max_message: usize,
}

struct Request {
    id: String,
    text: String,
    call: Call,
}

struct Call {
    method: String,
    answer: oneshot::Sender<Result<Answer>>,
}

/// The result of a call. Events after `seq` are not in it.
#[derive(Debug)]
pub(crate) struct Answer {
    pub seq: u64,
    pub payload: Value,
}

/// An event and its place among the events of the connection.
#[derive(Debug)]
pub(crate) struct Numbered {
    pub seq: u64,
    pub event: Value,
}

/// An answer on its way.
pub(crate) struct Pending {
    method: String,
    sent: std::time::Instant,
    answer: oneshot::Receiver<Result<Answer>>,
    open: watch::Receiver<()>,
}

impl Control {
    /// Sends a request now. Requests leave in the order of the calls.
    pub fn send(&self, method: &str, payload: &Value) -> Result<Pending> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed).to_string();
        let request = json!({"type": "request", "id": id, "method": method, "payload": payload});
        let text = request.to_string();
        if text.len() > self.max_message {
            return Err(Error::TooLarge {
                method: method.to_owned(),
            });
        }
        let (answer, receiver) = oneshot::channel();
        let method = method.to_owned();
        let call = Call {
            method: method.clone(),
            answer,
        };
        self.requests
            .send(Some(Request { id, text, call }))
            .map_err(|_| Error::ConnectionLost)?;
        Ok(Pending {
            method,
            sent: std::time::Instant::now(),
            answer: receiver,
            open: self.open.clone(),
        })
    }

    /// The size of the largest request, in bytes.
    pub fn max_message(&self) -> usize {
        self.max_message
    }

    pub fn is_open(&self) -> bool {
        !self.requests.is_closed()
    }

    /// Closes the connection properly, so the server lets the client go at once.
    pub fn close(&self) {
        let _ = self.requests.send(None);
    }

    pub async fn call(&self, method: &str, payload: &Value) -> Result<Answer> {
        self.send(method, payload)?.within(CALL_TIMEOUT).await
    }
}

impl Pending {
    pub async fn within(mut self, limit: Duration) -> Result<Answer> {
        self.wait(limit).await
    }

    /// The same, for a caller that needs to know when a late answer comes.
    pub async fn wait(&mut self, limit: Duration) -> Result<Answer> {
        let result = match timeout(limit, self.end()).await {
            Ok(result) => result,
            Err(_) => Err(Error::Timeout {
                method: self.method.clone(),
            }),
        };
        traffic::ended(&self.method, self.sent, &result);
        result
    }

    /// The answer, or the end of the connection. A request that was sent at the moment of that end
    /// can stay in the queue: its `Call` is not dropped then, and only `open` tells.
    pub async fn end(&mut self) -> Result<Answer> {
        let answer = tokio::select! {
            biased;
            answer = &mut self.answer => answer.ok(),
            _ = self.open.changed() => self.answer.try_recv().ok(),
        };
        answer.unwrap_or(Err(Error::ConnectionLost))
    }
}

/// Connects and says hello. A server that refuses the hello gets one without a revision, which
/// is what servers from before revisions expect.
pub(crate) async fn connect(
    shared: &Arc<Shared>,
    hello: &Hello,
) -> Result<(Control, Welcome, Events)> {
    let (socket, welcome) = match greet(shared, hello).await {
        Err(Error::HelloRefused(_)) if hello.api_revision.is_some() => {
            let old = Hello {
                api_revision: None,
                ..hello.clone()
            };
            greet(shared, &old).await?
        }
        result => result?,
    };
    let (requests, request_receiver) = mpsc::unbounded_channel();
    let (events, event_receiver) = mpsc::unbounded_channel();
    let (is_open, open) = watch::channel(());
    tokio::spawn(run(socket, request_receiver, events, is_open));
    let control = Control {
        requests,
        open,
        next_id: Arc::new(AtomicU64::new(1)),
        max_message: welcome.max_message(),
    };
    Ok((control, welcome, event_receiver))
}

async fn greet(shared: &Arc<Shared>, hello: &Hello) -> Result<(Socket, Welcome)> {
    let mut socket = shared.dialer.open_control(shared).await?;
    let mut hello = hello.clone();
    if shared.dialer.is_plain_http() {
        // Another computer can have the address now: nothing proves that it is the same server.
        hello.token = None;
    }
    socket
        .send(Message::text(hello.to_text()))
        .await
        .map_err(|_| Error::ConnectionLost)?;
    let first = timeout(OPEN_TIMEOUT, socket.next())
        .await
        .map_err(|_| Error::Unreachable("no welcome in time".into()))?;
    match first {
        Some(Ok(Message::Text(text))) => Ok((socket, Welcome::parse(&text)?)),
        Some(Ok(Message::Close(Some(frame)))) if frame.code == CloseCode::Policy => {
            Err(Error::Incompatible(frame.reason.to_string()))
        }
        Some(Ok(Message::Close(Some(frame)))) => {
            Err(Error::HelloRefused(u16::from(frame.code).to_string()))
        }
        _ => Err(Error::HelloRefused("closed".into())),
    }
}

/// Serves the connection until it ends. The waiting calls then fail, because `_is_open` and their
/// senders are dropped, and the event channel closes.
async fn run(
    socket: Socket,
    requests: mpsc::UnboundedReceiver<Option<Request>>,
    events: mpsc::UnboundedSender<Numbered>,
    _is_open: watch::Sender<()>,
) {
    let mut waiting = HashMap::new();
    move_messages(socket, requests, &events, &mut waiting).await;
    // Only here, once `Control::is_open` is false: a call that fails can then wait for the next
    // connection without finding this one again.
    drop(waiting);
}

async fn move_messages(
    mut socket: Socket,
    mut requests: mpsc::UnboundedReceiver<Option<Request>>,
    events: &mpsc::UnboundedSender<Numbered>,
    waiting: &mut HashMap<String, Call>,
) {
    let mut silence = 0;
    let mut next_ping = Instant::now() + PING_EVERY;
    loop {
        tokio::select! {
            request = requests.recv() => {
                let Some(Some(request)) = request else {
                    let _ = socket.close(None).await;
                    return;
                };
                waiting.insert(request.id, request.call);
                if socket.send(Message::text(request.text)).await.is_err() {
                    return;
                }
            }
            message = socket.next() => {
                silence = 0;
                next_ping = Instant::now() + PING_EVERY;
                match message {
                    Some(Ok(Message::Text(text))) => receive(&text, waiting, events),
                    Some(Ok(Message::Close(frame))) => {
                        let code = frame.map(|frame| u16::from(frame.code));
                        log::info!("control connection closed by the server: {code:?}");
                        return;
                    }
                    Some(Ok(_)) => {}
                    Some(Err(_)) | None => return,
                }
            }
            _ = sleep_until(next_ping) => {
                silence += 1;
                next_ping = Instant::now() + PING_EVERY;
                let ping = Message::Ping(Default::default());
                if silence > MAX_SILENCE || socket.send(ping).await.is_err() {
                    log::warn!("control connection lost: no answer to pings");
                    return;
                }
            }
        }
    }
}

#[derive(Deserialize)]
struct Incoming {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    id: String,
    #[serde(default)]
    seq: u64,
    #[serde(default)]
    payload: Value,
    error: Option<ServerError>,
}

#[derive(Deserialize)]
struct ServerError {
    code: String,
    #[serde(default)]
    message: String,
    #[serde(default)]
    status: u16,
}

fn receive(
    text: &str,
    waiting: &mut HashMap<String, Call>,
    events: &mpsc::UnboundedSender<Numbered>,
) {
    traffic::received(text.len());
    let Ok(message) = crate::json::read::<Incoming>(text) else {
        log::warn!("control: skipped an unreadable message");
        return;
    };
    match message.kind.as_str() {
        "event" => {
            traffic::event();
            let _ = events.send(Numbered {
                seq: message.seq,
                event: message.payload,
            });
        }
        "response" => {
            let Some(call) = waiting.remove(&message.id) else {
                return;
            };
            let result = match message.error {
                None => Ok(Answer {
                    seq: message.seq,
                    payload: message.payload,
                }),
                Some(error) => Err(Error::Server {
                    method: call.method,
                    code: error.code,
                    status: error.status,
                    message: error.message,
                }),
            };
            let _ = call.answer.send(result);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests;
