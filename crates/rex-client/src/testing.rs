//! A fake server, for the unit tests.

use std::path::PathBuf;
use std::sync::Arc;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::UnixListener;
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
use tokio_tungstenite::tungstenite::http::header::SEC_WEBSOCKET_PROTOCOL;

use crate::control;
use crate::dial::{Dialer, Programs, Stream};
use crate::hello::Hello;
use crate::outbox::Task;
use crate::shared::{Link, Shared, Update};
use crate::socket::Socket;

pub const WELCOME: &str = r#"{"type":"welcome","protocol":"rex.control.v1",
    "limits":{"max_message_bytes":65536}}"#;

/// A socket of our own, removed at the end.
pub struct Place(pub PathBuf);

impl Place {
    pub fn new(name: &str) -> (Self, UnixListener) {
        let name = format!("dinorex-{name}-{}.sock", std::process::id());
        let path = std::env::temp_dir().join(name);
        let listener = UnixListener::bind(&path).unwrap();
        (Place(path), listener)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub async fn accept(listener: &UnixListener) -> Socket {
    let (stream, _) = listener.accept().await.unwrap();
    let protocol = |request: &Request, mut response: Response| {
        let protocol = request.headers()[SEC_WEBSOCKET_PROTOCOL].clone();
        response
            .headers_mut()
            .insert(SEC_WEBSOCKET_PROTOCOL, protocol);
        Ok(response)
    };
    tokio_tungstenite::accept_hdr_async(Box::new(stream) as Box<dyn Stream>, protocol)
        .await
        .unwrap()
}

pub async fn read(socket: &mut Socket) -> Value {
    let message = socket.next().await.unwrap().unwrap();
    serde_json::from_str(message.to_text().unwrap()).unwrap()
}

/// The parts of a client that is not connected.
pub struct Parts {
    pub shared: Arc<Shared>,
    pub updates: mpsc::UnboundedReceiver<Update>,
    pub tasks: mpsc::UnboundedReceiver<Task>,
}

pub fn parts(place: &Place) -> Parts {
    let (update_sender, updates) = mpsc::unbounded_channel();
    let (outbox, tasks) = mpsc::unbounded_channel();
    let shared = Shared::new(
        Handle::current(),
        Dialer::new(place.0.clone().into(), Programs::default()),
        true,
        Default::default(),
        None,
        update_sender,
        outbox,
    );
    Parts {
        shared: Arc::new(shared),
        updates,
        tasks,
    }
}

/// Connects the client. Returns the server's side.
pub async fn connect(shared: &Arc<Shared>, listener: &UnixListener) -> Socket {
    let hello = Hello {
        name: "test".into(),
        version: "0".into(),
        api_revision: Some(69),
        token: None,
    };
    let server = async {
        let mut socket = accept(listener).await;
        read(&mut socket).await;
        socket.send(Message::text(WELCOME)).await.unwrap();
        socket
    };
    let (client, socket) = tokio::join!(control::connect(shared, &hello), server);
    let (control, _, _) = client.unwrap();
    shared.link.send_replace(Some(Link {
        control,
        instance_id: "run:1".into(),
    }));
    socket
}

/// Answers the call for a ticket, then the first message of the stream.
pub async fn answer_stream(
    control: &mut Socket,
    listener: &UnixListener,
    answer: Vec<u8>,
) -> Socket {
    let id = read(control).await["id"].clone();
    let payload = json!({"ticket": "AAECAwQFBgcICQoLDA0ODw"});
    let ticket = json!({"type": "response", "id": id, "payload": payload});
    let ticket = Message::text(ticket.to_string());
    control.send(ticket).await.unwrap();
    let mut stream = accept(listener).await;
    stream.next().await.unwrap().unwrap();
    stream.send(Message::binary(answer)).await.unwrap();
    stream
}

/// The first message of a stream that the server accepts.
pub fn welcome() -> Vec<u8> {
    let mut welcome = vec![0x81];
    welcome.extend([0; 31]);
    welcome
}
