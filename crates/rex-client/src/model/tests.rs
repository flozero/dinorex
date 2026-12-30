use std::collections::HashSet;

use serde_json::json;

use super::*;
use crate::layout::{Anchor, Place};
use crate::spec::BlockSpec;
use crate::view::{Direction, Rect, Side};

const SESSION: &str = "session:1";

fn block(name: &str) -> BlockId {
    BlockId::new(name)
}

fn window(name: &str) -> WindowId {
    WindowId::new(name)
}

/// A view as the server sends it. Window `w1` holds `a` and `b` side by side, or only the blocks
/// asked for. Window `w2` holds `z`.
fn view(revision: u64, blocks: &[&str], focused: &str) -> Session {
    let info = |id: &str| json!({"block_id": id, "label": "shell", "ui": ["terminal"]});
    let leaf = |id: &str| json!({"rect": [0, 0, 1, 1], "block_id": id});
    let mut layout = leaf(blocks[0]);
    for (at, id) in blocks.iter().enumerate().skip(1) {
        layout = json!({"rect": [0, 0, 1, 1], "split": {
            "split_id": format!("split:{at}"), "direction": "horizontal", "ratio": 0.5,
            "before": layout, "after": leaf(id),
        }});
    }
    let listed: Vec<Value> = blocks.iter().map(|id| info(id)).collect();
    let one_layer = |layout: Value, blocks: Vec<Value>| {
        json!([{
            "layer_id": "layer:1", "kind": "tiled", "bounds": [0, 0, 1, 1],
            "layout": layout, "blocks": blocks,
        }])
    };
    let active = if focused == "z" { "w2" } else { "w1" };
    let focused = if focused == "z" { blocks[0] } else { focused };
    let view = json!({
        "session_id": SESSION, "revision": revision, "label": "work", "active_window_id": active,
        "windows": [
            {"window_id": "w1", "label": "one", "focused_block_id": focused,
             "layers": one_layer(layout, listed)},
            {"window_id": "w2", "label": "two", "focused_block_id": "z",
             "layers": one_layer(leaf("z"), vec![info("z")])},
        ],
    });
    serde_json::from_value(view).unwrap()
}

struct Test {
    model: Model,
    session: SessionId,
}

impl Test {
    fn new(view: Session) -> Self {
        let mut model = Model::default();
        let session = SessionId::new(SESSION);
        model.add_session(&session);
        model.set_view(view);
        Test { model, session }
    }

    fn change(&mut self, op: OpId, change: Change) {
        self.model.change(&self.session, op, change);
    }

    fn confirm(&mut self, op: OpId, revision: u64) {
        self.model.confirm(op, &self.session, revision);
    }

    fn shown(&mut self) -> Arc<Session> {
        self.model.publish();
        self.model.state().sessions[0].clone()
    }

    /// The blocks of a window in layout order.
    fn blocks(&mut self, id: &str) -> Vec<String> {
        let shown = self.shown();
        let window = shown.window(&window(id)).unwrap();
        window.blocks().map(|block| block.id.to_string()).collect()
    }

    fn focused(&mut self) -> String {
        let shown = self.shown();
        shown
            .active()
            .unwrap()
            .focused_block
            .clone()
            .unwrap()
            .to_string()
    }
}

fn split_beside(anchor: &str, new: &str, known: &[&str]) -> Change {
    Change::Split {
        place: Place {
            anchor: Anchor::Block(block(anchor)),
            direction: Direction::Horizontal,
            side: Side::After,
            ratio: 0.5,
        },
        split: SplitId::new("pending:split:1"),
        block: Box::new(BlockSpec::shell().stand_in(block(new), None)),
        focus: true,
        known: known.iter().map(|id| block(id)).collect::<HashSet<_>>(),
    }
}

#[test]
fn a_change_shows_at_once_and_stays_until_the_view_has_it() {
    let mut test = Test::new(view(1, &["a", "b"], "a"));
    test.change(1, Change::FocusBlock(block("b")));
    assert_eq!(test.focused(), "b");

    // Another change of the server, from before ours.
    test.model.set_view(view(2, &["a", "b"], "a"));
    assert_eq!(test.focused(), "b");
    test.confirm(1, 3);
    assert_eq!(test.focused(), "b");
    test.model.set_view(view(3, &["a", "b"], "b"));
    assert_eq!(test.focused(), "b");

    // The change is gone: a later focus by another client shows.
    test.model.set_view(view(4, &["a", "b"], "a"));
    assert_eq!(test.focused(), "a");
}

#[test]
fn a_refused_change_goes_away_and_leaves_the_others() {
    let mut test = Test::new(view(1, &["a", "b"], "a"));
    test.change(1, Change::CloseBlock(block("a")));
    test.change(2, Change::FocusWindow(window("w2")));
    assert_eq!(test.blocks("w1"), ["b"]);
    test.model.cancel(1);
    assert_eq!(test.blocks("w1"), ["a", "b"]);
    assert_eq!(test.focused(), "z");
}

#[test]
fn an_older_view_is_ignored() {
    let mut test = Test::new(view(5, &["a", "b"], "a"));
    test.model.set_view(view(4, &["a"], "a"));
    assert_eq!(test.blocks("w1"), ["a", "b"]);
}

#[test]
fn a_new_pane_keeps_its_place_when_its_real_id_comes() {
    let mut test = Test::new(view(1, &["a"], "a"));
    test.change(1, split_beside("a", "pending:block:1", &["a", "z"]));
    assert_eq!(test.blocks("w1"), ["a", "pending:block:1"]);
    assert_eq!(test.focused(), "pending:block:1");
    let half = Rect::from([0.5, 0.0, 0.5, 1.0]);
    let layout = test.shown().windows[0].layers[0].layout.clone().unwrap();
    assert_eq!(layout.rect_of(&block("pending:block:1")), Some(half));

    // Typed before the answer: a second change on the pending pane.
    test.change(
        2,
        Change::BlockLabel {
            block: block("pending:block:1"),
            label: "mine".into(),
        },
    );
    test.model.name("pending:block:1", Some("n"));
    test.confirm(1, 2);
    assert_eq!(test.blocks("w1"), ["a", "n"]);
    assert_eq!(test.focused(), "n");
    assert_eq!(test.shown().block(&block("n")).unwrap().label, "mine");

    test.model.set_view(view(2, &["a", "n"], "n"));
    assert_eq!(test.blocks("w1"), ["a", "n"]);
}

#[test]
fn a_view_that_comes_before_the_answer_does_not_show_the_pane_twice() {
    let mut test = Test::new(view(1, &["a"], "a"));
    test.change(1, split_beside("a", "pending:block:1", &["a", "z"]));
    test.model.set_view(view(2, &["a", "n"], "n"));
    assert_eq!(test.blocks("w1"), ["a", "n"]);
    test.model.name("pending:block:1", Some("n"));
    test.confirm(1, 2);
    assert_eq!(test.blocks("w1"), ["a", "n"]);
}

#[test]
fn an_old_pending_id_still_works() {
    let mut test = Test::new(view(1, &["a", "n"], "a"));
    test.model.name("pending:block:1", Some("n"));
    test.change(2, Change::FocusBlock(block("pending:block:1")));
    assert_eq!(test.focused(), "n");
}

#[test]
fn closing_gives_focus_to_the_pane_used_last() {
    let mut test = Test::new(view(1, &["a", "b", "c"], "c"));
    test.change(1, Change::FocusBlock(block("a")));
    test.change(2, Change::FocusBlock(block("b")));
    test.change(3, Change::CloseBlock(block("b")));
    assert_eq!(test.focused(), "a");
}

#[test]
fn closing_the_last_pane_closes_the_window() {
    let mut test = Test::new(view(1, &["a"], "a"));
    test.change(1, Change::CloseBlock(block("a")));
    let shown = test.shown();
    assert_eq!(shown.windows.len(), 1);
    assert_eq!(shown.active_window, Some(window("w2")));
}

#[test]
fn a_swap_the_view_already_has_is_not_done_twice() {
    let mut test = Test::new(view(1, &["a", "b"], "a"));
    let swap = Change::Swap {
        first: block("a"),
        second: block("b"),
    };
    test.change(1, swap);
    assert_eq!(test.blocks("w1"), ["b", "a"]);
    assert_eq!(test.focused(), "a");
    test.model.set_view(view(2, &["b", "a"], "a"));
    assert_eq!(test.blocks("w1"), ["b", "a"]);
}

#[test]
fn a_swap_between_windows_takes_the_focus_along() {
    let mut test = Test::new(view(1, &["a", "b"], "a"));
    test.change(
        1,
        Change::Swap {
            first: block("a"),
            second: block("z"),
        },
    );
    assert_eq!(test.blocks("w1"), ["z", "b"]);
    assert_eq!(test.blocks("w2"), ["a"]);
    assert_eq!(test.focused(), "a");
}

#[test]
fn a_pane_moves_to_another_window_with_its_focus() {
    let mut test = Test::new(view(1, &["a", "b"], "a"));
    let place = Place {
        anchor: Anchor::Block(block("z")),
        direction: Direction::Vertical,
        side: Side::Before,
        ratio: 0.5,
    };
    test.change(
        1,
        Change::MoveBlock {
            block: block("a"),
            place,
            split: SplitId::new("pending:split:1"),
        },
    );
    assert_eq!(test.blocks("w1"), ["b"]);
    assert_eq!(test.blocks("w2"), ["a", "z"]);
    assert_eq!(test.focused(), "a");
}

#[test]
fn moving_beside_a_closed_pane_changes_nothing() {
    let mut test = Test::new(view(1, &["a", "b"], "a"));
    let place = Place {
        anchor: Anchor::Block(block("gone")),
        direction: Direction::Vertical,
        side: Side::Before,
        ratio: 0.5,
    };
    test.change(
        1,
        Change::MoveBlock {
            block: block("a"),
            place,
            split: SplitId::new("pending:split:1"),
        },
    );
    assert_eq!(test.blocks("w1"), ["a", "b"]);
}

#[test]
fn focusing_another_pane_ends_the_zoom() {
    let mut test = Test::new(view(1, &["a", "b"], "a"));
    test.change(
        1,
        Change::Zoom {
            block: block("b"),
            on: true,
        },
    );
    let zoomed = test.shown().windows[0].clone();
    assert_eq!(zoomed.zoomed_block, Some(block("b")));
    assert_eq!(zoomed.tiled_zoomed_block, Some(block("b")));
    test.change(2, Change::FocusBlock(block("a")));
    let restored = test.shown().windows[0].clone();
    assert_eq!(restored.zoomed_block, None);
    assert_eq!(restored.tiled_zoomed_block, None);
}

#[test]
fn windows_move_and_empty_labels_bring_back_the_default() {
    let mut test = Test::new(view(1, &["a"], "a"));
    test.change(
        1,
        Change::MoveWindow {
            window: window("w2"),
            before: Some(window("w1")),
        },
    );
    test.change(
        2,
        Change::WindowLabel {
            window: window("w1"),
            label: String::new(),
        },
    );
    let shown = test.shown();
    assert_eq!(shown.windows[0].id, window("w2"));
    assert_eq!(shown.windows[1].custom_label(), None);
    assert_eq!(shown.windows[0].custom_label(), Some("two"));
}

#[test]
fn a_lost_connection_keeps_only_what_is_asked_again() {
    let mut test = Test::new(view(1, &["a"], "a"));
    test.change(1, split_beside("a", "pending:block:1", &["a", "z"]));
    test.change(2, Change::FocusWindow(window("w2")));
    test.model.disconnected();
    assert_eq!(test.blocks("w1"), ["a", "pending:block:1"]);
    assert_eq!(test.focused(), "pending:block:1");
}

#[test]
fn one_view_is_read_at_a_time() {
    let mut test = Test::new(view(3, &["a"], "a"));
    let session = test.session.clone();
    assert!(!test.model.start_refresh(&session));
    test.model.view_changed(&session, Some(3));
    assert!(!test.model.start_refresh(&session));
    test.model.view_changed(&session, Some(5));
    assert!(test.model.start_refresh(&session));
    assert!(!test.model.start_refresh(&session));

    // The answer is from before the last change: it must be read again.
    test.model.set_view(view(4, &["a"], "a"));
    assert!(test.model.start_refresh(&session));
    test.model.set_view(view(5, &["a"], "a"));
    assert!(!test.model.start_refresh(&session));
}

#[test]
fn a_session_being_closed_is_hidden_until_the_server_refuses() {
    let mut test = Test::new(view(1, &["a"], "a"));
    let session = test.session.clone();
    test.model.close_session(&session, 1);
    test.model.publish();
    assert!(test.model.state().sessions.is_empty());
    test.model.cancel(1);
    assert_eq!(test.shown().id, session);
}

/// Three sessions, `1` to `3`, each with one block of its own.
fn three_sessions() -> Model {
    let mut model = Model::default();
    connect(&mut model, &["1", "2", "3"]);
    model
}

fn connect(model: &mut Model, sessions: &[&str]) {
    let infos = sessions.iter().map(|id| SessionInfo {
        session_id: SessionId::new(id),
        label: String::new(),
    });
    let server = Server {
        client_id: ClientId::new("client:1"),
        host_id: None,
        instance_id: "run:1".into(),
        api_revision: 69,
    };
    model.connected(server, infos.collect());
    for id in sessions {
        let mut view = view(1, &[&format!("block:{id}")], "z");
        view.id = SessionId::new(id);
        model.set_view(view);
    }
    model.keep_shown_blocks();
    model.publish();
}

fn order(model: &mut Model) -> String {
    model.publish();
    let state = model.state();
    state.sessions.iter().map(|it| it.id.to_string()).collect()
}

#[test]
fn a_refused_session_move_goes_back() {
    let mut model = three_sessions();
    let id = SessionId::new;
    model.show_move(1, &id("3"), Some(&id("1")));
    model.show_move(2, &id("3"), Some(&id("2")));
    assert_eq!(order(&mut model), "132");
    model.cancel(1);
    assert_eq!(order(&mut model), "132");
    model.cancel(2);
    assert_eq!(order(&mut model), "123");
}

#[test]
fn an_accepted_session_move_stays() {
    let mut model = three_sessions();
    let id = SessionId::new;
    model.show_move(1, &id("3"), Some(&id("1")));
    model.confirm_move(1);
    assert_eq!(order(&mut model), "312");
    // The server's event for the same move, then one of another client.
    model.move_session(&id("3"), Some(&id("1")));
    assert_eq!(order(&mut model), "312");
    model.move_session(&id("3"), None);
    assert_eq!(order(&mut model), "123");
}

#[test]
fn a_failed_read_of_a_view_is_tried_again() {
    let mut test = Test::new(view(3, &["a"], "a"));
    let session = test.session.clone();
    test.model.view_changed(&session, None);
    assert!(test.model.start_refresh(&session));
    test.model.view_failed(&session);
    assert!(test.model.start_refresh(&session));
}

#[test]
fn a_new_connection_forgets_what_ended_during_the_cut() {
    let mut model = three_sessions();
    let progress = json!({"state": "set", "progress": 42});
    let title = json!({"title": "mine"});
    for name in ["block:1", "block:2"] {
        model.status_event(&block(name), "progress_report", 1, &progress);
        model.status_event(&block(name), "title_changed", 2, &title);
    }
    model.disconnected();
    assert_eq!(model.state().blocks.len(), 2);
    connect(&mut model, &["1", "3"]);
    let state = model.state();
    assert_eq!(state.blocks.len(), 1);
    let status = &state.blocks[&block("block:1")];
    assert_eq!((status.title.as_str(), &status.progress), ("mine", &None));
}

#[test]
fn a_session_is_settled_once_the_server_has_every_change() {
    let mut test = Test::new(view(1, &["a"], "a"));
    assert!(test.shown().settled);
    test.change(1, Change::CloseWindow(window("w1")));
    assert!(!test.shown().settled);
    test.confirm(1, 2);
    assert!(!test.shown().settled, "the view does not have it yet");
    test.model.set_view(view(2, &["a"], "a"));
    assert!(test.shown().settled);

    // The view can come before the answer: the app must hear of the answer too.
    test.change(2, Change::CloseWindow(window("w1")));
    test.model.set_view(view(3, &["a"], "a"));
    assert!(!test.shown().settled);
    test.confirm(2, 3);
    assert!(test.model.publish());
    assert!(test.shown().settled);
}

#[test]
fn a_session_is_not_settled_before_the_end_of_a_chain() {
    let mut test = Test::new(view(1, &["a"], "a"));
    let sessions = [test.session.clone()];
    test.model.hold(&sessions);
    test.change(1, Change::CloseWindow(window("w1")));
    test.confirm(1, 2);
    test.model.set_view(view(2, &["a"], "a"));
    assert!(!test.shown().settled, "it can still be put back");
    test.model.view_changed(&sessions[0], Some(3));
    test.model.let_go(&sessions);
    assert!(!test.shown().settled, "the server has something newer");
    test.model.set_view(view(3, &["a"], "a"));
    assert!(test.shown().settled);
}

#[test]
fn an_older_list_of_hosts_does_not_replace_a_newer_one() {
    let hosts = |ids: &[&str]| -> Vec<KnownHost> {
        let hosts = ids.iter().map(|id| json!({"id": id}));
        hosts
            .map(|host| serde_json::from_value(host).unwrap())
            .collect()
    };
    let mut model = Model::default();
    let (first, second) = (model.ask_known_hosts(), model.ask_known_hosts());
    assert!(model.set_known_hosts(second, hosts(&["bench", "studio"])));
    assert!(!model.set_known_hosts(first, hosts(&["bench"])));
    assert_eq!(model.state().known_hosts.len(), 2);
}
