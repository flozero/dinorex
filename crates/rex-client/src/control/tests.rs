use tokio::net::UnixListener;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
use tokio_tungstenite::tungstenite::http::header::SEC_WEBSOCKET_PROTOCOL;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;

use super::*;

const WELCOME: &str = r#"{"type":"welcome","protocol":"rex.control.v1",
    "limits":{"max_message_bytes":65536}}"#;

/// A socket in its own folder, removed at the end.
struct Place(std::path::PathBuf);

impl Place {
    fn new(name: &str) -> (Self, UnixListener) {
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

async fn accept(listener: &UnixListener) -> Socket {
    let (stream, _) = listener.accept().await.unwrap();
    let protocol = |request: &Request, mut response: Response| {
        let protocol = request.headers()[SEC_WEBSOCKET_PROTOCOL].clone();
        response
            .headers_mut()
            .insert(SEC_WEBSOCKET_PROTOCOL, protocol);
        Ok(response)
    };
    tokio_tungstenite::accept_hdr_async(stream, protocol)
        .await
        .unwrap()
}

async fn read(socket: &mut Socket) -> Value {
    let message = socket.next().await.unwrap().unwrap();
    serde_json::from_str(message.to_text().unwrap()).unwrap()
}

fn hello() -> Hello {
    Hello {
        name: "test".into(),
        version: "0".into(),
        api_revision: Some(69),
        token: None,
    }
}

#[tokio::test]
async fn a_server_that_refuses_the_revision_gets_a_hello_without_it() {
    let (place, listener) = Place::new("old");
    let server = tokio::spawn(async move {
        let mut first = accept(&listener).await;
        assert_eq!(read(&mut first).await["api_revision"], 69);
        let frame = CloseFrame {
            code: CloseCode::Protocol,
            reason: "protocol error".into(),
        };
        first.close(Some(frame)).await.unwrap();
        let mut second = accept(&listener).await;
        assert_eq!(read(&mut second).await.get("api_revision"), None);
        second.send(Message::text(WELCOME)).await.unwrap();
    });
    let (_, welcome, _) = connect(&place.0, &hello()).await.unwrap();
    assert_eq!(welcome.api_revision, 0);
    server.await.unwrap();
}

#[tokio::test]
async fn a_server_without_a_common_revision_is_not_asked_again() {
    let (place, listener) = Place::new("incompatible");
    tokio::spawn(async move {
        let mut socket = accept(&listener).await;
        read(&mut socket).await;
        let frame = CloseFrame {
            code: CloseCode::Policy,
            reason: "no common API revision: update the client".into(),
        };
        socket.close(Some(frame)).await.unwrap();
    });
    let result = connect(&place.0, &hello()).await;
    assert!(matches!(result, Err(Error::Incompatible(_))));
}

#[tokio::test]
async fn answers_find_their_call_in_any_order() {
    let (place, listener) = Place::new("calls");
    tokio::spawn(async move {
        let mut socket = accept(&listener).await;
        read(&mut socket).await;
        socket.send(Message::text(WELCOME)).await.unwrap();
        let one = read(&mut socket).await["id"].clone();
        let two = read(&mut socket).await["id"].clone();
        let error = json!({"code": "not_found", "message": "private", "status": 404});
        for message in [
            json!({"type": "event", "seq": 1, "payload": {"type": "x"}}),
            json!({"type": "response", "id": two, "seq": 1, "error": error}),
            json!({"type": "response", "id": one, "seq": 1, "payload": {"ok": true}}),
        ] {
            let text = message.to_string();
            socket.send(Message::text(text)).await.unwrap();
        }
        // The third call gets no answer: the connection ends.
        read(&mut socket).await;
    });
    let (control, _, mut events) = connect(&place.0, &hello()).await.unwrap();
    let one = control.send("one", &json!({})).unwrap();
    let two = control.send("two", &json!({})).unwrap();
    let answer = one.within(CALL_TIMEOUT).await.unwrap();
    assert_eq!((answer.seq, answer.payload), (1, json!({"ok": true})));
    let error = two.within(CALL_TIMEOUT).await.unwrap_err();
    assert_eq!(error.to_string(), "two failed: not_found");
    assert_eq!(events.recv().await.unwrap().seq, 1);

    let lost = control.call("three", &json!({})).await;
    assert_eq!(lost.unwrap_err(), Error::ConnectionLost);
    assert!(!control.is_open());
    assert!(events.recv().await.is_none());
}

#[tokio::test]
async fn a_request_that_is_too_large_is_not_sent() {
    let (place, listener) = Place::new("large");
    tokio::spawn(async move {
        let mut socket = accept(&listener).await;
        read(&mut socket).await;
        socket.send(Message::text(WELCOME)).await.unwrap();
        socket.next().await;
    });
    let (control, _, _events) = connect(&place.0, &hello()).await.unwrap();
    let text = "x".repeat(70_000);
    let error = control.send("block.event", &json!({ "text": text }));
    assert!(matches!(error, Err(Error::TooLarge { .. })));
    assert!(control.is_open());
}
