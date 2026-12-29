use serde_json::json;

use super::*;
use crate::change::Change;
use crate::testing::{Parts, Place, connect, parts, read};
use crate::view::Session;

const SOON: Duration = Duration::from_secs(5);

#[test]
fn finds_ids_but_not_typed_text() {
    let mut payload = json!({
        "block_id": "pending:1",
        "block_ids": ["pending:2", "block:3"],
        "event": {"type": "paste", "payload": {"text": "pending:4", "x_id": "pending:5"}},
    });
    let ids = ids_in(payload.as_object_mut().unwrap());
    assert_eq!(ids, ["pending:1", "pending:2", "block:3"]);
}

fn session() -> SessionId {
    SessionId::new("session:1")
}

/// A session with the blocks `a` and `b` side by side.
fn show_session(shared: &Shared) {
    let leaf = |id: &str| json!({"rect": [0, 0, 1, 1], "block_id": id});
    let view: Session = serde_json::from_value(json!({
        "session_id": session(), "revision": 1, "active_window_id": "w",
        "windows": [{"window_id": "w", "focused_block_id": "a", "layers": [{
            "layer_id": "layer:1", "kind": "tiled", "bounds": [0, 0, 1, 1],
            "layout": {"rect": [0, 0, 1, 1], "split": {
                "split_id": "s", "direction": "horizontal", "ratio": 0.5,
                "before": leaf("a"), "after": leaf("b"),
            }},
            "blocks": [{"block_id": "a"}, {"block_id": "b"}],
        }]}],
    }))
    .unwrap();
    shared.edit(|model| {
        model.add_session(&session());
        model.set_view(view);
    });
}

fn creating(id: OpId, anchor: &str, block: &str) -> Op {
    let mut op = Op::new(id, "session.new_split", json!({ "anchor_id": anchor }));
    op.creates = Some(Creates {
        block: BlockId::new(block),
        split: None,
        window: None,
    });
    op
}

fn key(id: OpId, block: &str) -> Op {
    Op::new(id, "block.event", json!({ "block_id": block }))
}

fn no_change(_: &mut crate::model::Model, _: OpId) {}

#[tokio::test]
async fn a_pane_beside_a_refused_one_is_refused_too() {
    let (place, listener) = Place::new("refused");
    let Parts { shared, tasks, .. } = parts(&place);
    let _server = connect(&shared, &listener).await;
    tokio::spawn(run(shared.clone(), tasks));
    let second = creating(2, "pending:block:1", "pending:block:2");
    shared.act(&session(), second, no_change).unwrap();
    shared.name("pending:block:1", None);
    let id = timeout(SOON, shared.real_id("pending:block:2")).await;
    assert_eq!(id.expect("still waits"), Err(Error::Unknown("block")));
}

#[tokio::test]
async fn a_key_held_back_does_not_go_to_a_later_connection() {
    let (place, listener) = Place::new("held");
    let Parts {
        shared,
        tasks,
        mut updates,
    } = parts(&place);
    let first = connect(&shared, &listener).await;
    tokio::spawn(run(shared.clone(), tasks));
    let held = key(2, "pending:block:1");
    shared.act(&session(), held, no_change).unwrap();
    drop(first);
    let mut second = connect(&shared, &listener).await;
    shared.name("pending:block:1", Some("block:1"));
    shared
        .act(&session(), key(3, "block:2"), no_change)
        .unwrap();

    let sent = timeout(SOON, read(&mut second)).await.unwrap();
    assert_eq!(sent["payload"]["block_id"], "block:2");
    let failed = Update::Failed {
        id: 2,
        action: "block.event".into(),
        error: Error::NotConnected,
    };
    assert_eq!(updates.recv().await, Some(Update::Changed));
    assert_eq!(updates.recv().await, Some(failed));
}

#[tokio::test]
async fn a_new_pane_held_back_goes_to_a_later_connection() {
    let (place, listener) = Place::new("again");
    let Parts { shared, tasks, .. } = parts(&place);
    let first = connect(&shared, &listener).await;
    tokio::spawn(run(shared.clone(), tasks));
    let held = creating(2, "pending:block:1", "pending:block:2");
    shared.act(&session(), held, no_change).unwrap();
    drop(first);
    let mut second = connect(&shared, &listener).await;
    shared.name("pending:block:1", Some("block:1"));
    let sent = timeout(SOON, read(&mut second)).await.unwrap();
    assert_eq!(sent["payload"]["anchor_id"], "block:1");
}

#[tokio::test]
async fn a_divider_beside_a_refused_pane_goes_back() {
    let (place, _listener) = Place::new("divider");
    let Parts { shared, .. } = parts(&place);
    show_session(&shared);
    let before = shared.model().state();
    let change = Change::Ratio {
        split: SplitId::new("s"),
        ratio: 0.8,
    };
    shared.edit(|model| model.change(&session(), 1, change));
    assert_ne!(shared.model().state(), before);
    let payload = json!({"before_block_id": "a", "after_block_id": "pending:block:1"});
    let op = Op::new(1, "session.resize_pane", payload);
    shared.latest.send(&shared, "ratio s".into(), op);
    shared.name("pending:block:1", None);
    let undone = async {
        while shared.model().state() != before {
            tokio::task::yield_now().await;
        }
    };
    timeout(SOON, undone).await.expect("still moved");
}

#[tokio::test]
async fn an_answer_says_what_a_pending_id_became() {
    let (place, _listener) = Place::new("made");
    let Parts {
        shared,
        mut updates,
        ..
    } = parts(&place);
    let made = |id: &str| shared.made(&BlockId::new(id), id, BlockId::new);
    assert_eq!(made("block:1"), Made::As(BlockId::new("block:1")));
    assert_eq!(made("pending:block:1"), Made::Waiting);
    shared.name("pending:block:1", Some("block:1"));
    shared.name("pending:block:2", None);
    assert_eq!(made("pending:block:1"), Made::As(BlockId::new("block:1")));
    assert_eq!(made("pending:block:2"), Made::Refused);
    assert_eq!(updates.recv().await, Some(Update::Changed));
}
