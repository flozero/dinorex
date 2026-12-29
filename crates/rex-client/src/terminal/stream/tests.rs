use serde_json::json;
use tokio::net::UnixListener;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Error as WsError;

use super::super::readers::Door;
use super::*;
use crate::outbox;
use crate::testing::{Parts, Place, accept, connect, parts, read};

const SOON: std::time::Duration = std::time::Duration::from_secs(5);

/// Answers the call for a ticket, then the first message of the stream.
async fn answer_stream(control: &mut Socket, listener: &UnixListener, answer: Vec<u8>) -> Socket {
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

async fn serve_stream(control: &mut Socket, listener: &UnixListener) -> Socket {
    let mut welcome = vec![0x81];
    welcome.extend([0; 31]);
    let mut stream = answer_stream(control, listener, welcome).await;
    // The answer shows that the client reads the stream now.
    let ping = Message::Ping(Bytes::new());
    stream.send(ping).await.unwrap();
    assert!(stream.next().await.unwrap().unwrap().is_pong());
    stream
}

fn start(shared: &Arc<Shared>) -> mpsc::Receiver<TerminalOutput> {
    let (output, reader) = mpsc::channel(4);
    let (session, block) = (SessionId::new("session:1"), BlockId::new("block:1"));
    let door = Arc::new(Door::default());
    door.enter(output).unwrap();
    let readers = Readers::new(door);
    tokio::spawn(run(shared.clone(), session, block, readers));
    reader
}

fn is_clean_close(message: Option<Result<Message, WsError>>) -> bool {
    matches!(message, Some(Ok(Message::Close(Some(frame)))) if frame.code == CloseCode::Normal)
}

#[tokio::test]
async fn a_dropped_stream_always_says_goodbye() {
    let (place, listener) = Place::new("dropped");
    let Parts { shared, tasks, .. } = parts(&place);
    tokio::spawn(outbox::run(shared.clone(), tasks));
    let mut control = connect(&shared, &listener).await;
    for _ in 0..30 {
        let reader = start(&shared);
        let mut stream = serve_stream(&mut control, &listener).await;
        drop(reader);
        let last = timeout(SOON, stream.next()).await.unwrap();
        assert!(is_clean_close(last));
    }
}

#[tokio::test]
async fn a_reader_does_not_hear_that_the_last_stream_was_still_there() {
    let (place, listener) = Place::new("taken");
    let Parts { shared, tasks, .. } = parts(&place);
    tokio::spawn(outbox::run(shared.clone(), tasks));
    let mut control = connect(&shared, &listener).await;
    let mut reader = start(&shared);
    answer_stream(&mut control, &listener, vec![0x82, ALREADY_OPEN]).await;
    let stream = serve_stream(&mut control, &listener).await;
    assert!(reader.try_recv().is_err());
    // This one was lost.
    drop(stream);
    let heard = timeout(SOON, reader.recv()).await.unwrap();
    assert_eq!(heard, Some(TerminalOutput::Reconnecting));
}

#[tokio::test]
async fn a_closed_client_ends_its_streams() {
    let (place, listener) = Place::new("ended");
    let Parts { shared, tasks, .. } = parts(&place);
    tokio::spawn(outbox::run(shared.clone(), tasks));
    let mut control = connect(&shared, &listener).await;
    let mut reader = start(&shared);
    let mut stream = serve_stream(&mut control, &listener).await;
    shared.closing.send_replace(true);
    let last = timeout(SOON, reader.recv()).await.expect("goes on");
    assert_eq!(last, Some(TerminalOutput::Ended(Some(Error::Closed))));
    assert!(is_clean_close(stream.next().await));
    assert_eq!(reader.recv().await, None);
}

#[tokio::test]
async fn a_closed_client_ends_a_stream_that_waits_for_the_server() {
    let (place, _listener) = Place::new("waiting");
    let Parts { shared, .. } = parts(&place);
    let mut reader = start(&shared);
    tokio::task::yield_now().await;
    shared.closing.send_replace(true);
    let last = timeout(SOON, reader.recv()).await.expect("goes on");
    assert_eq!(last, Some(TerminalOutput::Ended(Some(Error::Closed))));
}

fn close(code: u16) -> Stop {
    closed(Some(CloseFrame {
        code: code.into(),
        reason: Default::default(),
    }))
}

#[test]
fn a_closed_block_ends_the_stream() {
    assert!(matches!(close(4000), Stop::End(End::Finished(None))));
}

#[test]
fn a_stopping_server_leaves_the_stream_to_resume() {
    assert!(matches!(close(1001), Stop::Lost));
    assert!(matches!(closed(None), Stop::Lost));
}

#[test]
fn other_closes_need_a_new_ticket() {
    assert!(matches!(close(1013), Stop::StartOver(_)));
    assert!(matches!(close(4006), Stop::StartOver(_)));
}

#[test]
fn a_missing_block_is_final_but_a_conflict_is_not() {
    let server = |code: &str| Error::Server {
        method: "data.connect".into(),
        code: code.into(),
        status: 404,
        message: String::new(),
    };
    assert!(is_final(&server("not_found")));
    // Not attached to the session yet.
    assert!(!is_final(&server("conflict")));
}

#[tokio::test]
async fn a_long_cut_does_not_count_as_failures() {
    let (place, _listener) = Place::new("counts");
    let mut stream = Stream {
        shared: parts(&place).shared,
        session: SessionId::new("session:1"),
        block: BlockId::new("block:1"),
        place: None,
        is_taken: false,
        waits: Backoff::default(),
        failures: 0,
    };
    let refused = || Stop::StartOver(Error::Stream("refused".into()));
    for _ in 0..50 {
        assert!(stream.stopped(Stop::Lost, true).is_none());
    }
    assert!(stream.stopped(refused(), true).is_none());
    for _ in 0..MAX_FAILURES {
        assert!(stream.stopped(refused(), false).is_none());
    }
    let end = stream.stopped(refused(), false);
    assert!(matches!(end, Some(End::Finished(Some(_)))));
}
