//! What the client shows at once must be what the server then says.

use std::time::Duration;

use rex_client::*;

use crate::client::*;
use crate::server::Server;

pub fn beside(block: &BlockId) -> NewSplit {
    NewSplit {
        anchor: Anchor::Block(block.clone()),
        direction: Direction::Horizontal,
        side: Side::After,
        ratio: 0.5,
        block: BlockSpec::command(&["cat"]),
        focus: true,
    }
}

/// A view as text, without what cannot be known before the answer: new ids, owners, revisions.
fn shape(view: &Session, known: &Session) -> String {
    let mut text = format!("{}\n", view.label);
    let block_name = |id: &BlockId| match known.block(id) {
        Some(_) => id.to_string(),
        None => "new".into(),
    };
    for window in &view.windows {
        let active = view.active_window.as_ref() == Some(&window.id);
        let name = match known.window(&window.id) {
            Some(_) => format!("{} {}", window.id, window.label),
            None => "new".into(),
        };
        text += &format!("{name} active={active}");
        for (what, block) in [
            ("focus", &window.focused_block),
            ("zoom", &window.zoomed_block),
            ("tiled zoom", &window.tiled_zoomed_block),
        ] {
            text += &format!(" {what}={:?}", block.as_ref().map(block_name));
        }
        for layer in &window.layers {
            for block in &layer.blocks {
                let rect = layer.layout.as_ref().unwrap().rect_of(&block.id).unwrap();
                let Rect { x, y, w, h } = rect;
                let name = block_name(&block.id);
                text += &format!("\n  {name} {} {x:.4} {y:.4} {w:.4} {h:.4}", block.label);
            }
        }
        text.push('\n');
    }
    text
}

/// Runs an action, then checks what the client showed at once, and what it shows in the end,
/// against the server.
fn check(client: &Client, session: &SessionId, name: &str, action: impl Fn(&Rex, &Session)) {
    let before = client.view(session);
    action(&client.rex, &before);
    let shown = client.view(session);
    // Runs after the action: the server keeps them in order.
    let settled = client.view(session).active().unwrap().focused_block.clone();
    client.rex.focus_block(session, &settled.unwrap()).unwrap();
    client.wait(name, |state| {
        let view = state.session(session).unwrap();
        view.revision > before.revision && !view.blocks().any(|block| block.id.is_pending())
    });
    std::thread::sleep(Duration::from_millis(60));
    let server = shape(&client.server_view(session), &before);
    assert_eq!(shape(&shown, &before), server, "{name}: shown at once");
    let last = shape(&client.view(session), &before);
    assert_eq!(last, server, "{name}: in the end");
}

fn block_at(view: &Session, window: usize, at: usize) -> BlockId {
    view.windows[window].blocks().nth(at).unwrap().id.clone()
}

#[test]
#[ignore = "needs the rex command"]
fn actions_show_what_the_server_does() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    let cat = BlockSpec::command(&["cat"]);
    let (id, _) = client.session("work", &cat);
    let undo = Duration::from_secs(30);

    check(&client, &id, "split right", |rex, view| {
        rex.split(&id, &beside(&block_at(view, 0, 0))).unwrap();
    });
    check(&client, &id, "split above", |rex, view| {
        let split = NewSplit {
            direction: Direction::Vertical,
            side: Side::Before,
            ratio: 0.3,
            ..beside(&block_at(view, 0, 1))
        };
        rex.split(&id, &split).unwrap();
    });
    check(&client, &id, "split along all of it", |rex, view| {
        let Content::Split(root) = &view.windows[0].layers[0].layout.as_ref().unwrap().content
        else {
            panic!("not split");
        };
        let split = NewSplit {
            anchor: Anchor::Split(root.id.clone()),
            direction: Direction::Vertical,
            focus: false,
            ..beside(&block_at(view, 0, 0))
        };
        rex.split(&id, &split).unwrap();
    });
    check(&client, &id, "divider", |rex, view| {
        let Content::Split(root) = &view.windows[0].layers[0].layout.as_ref().unwrap().content
        else {
            panic!("not split");
        };
        for ratio in [0.45, 0.5, 0.55, 0.6, 0.65] {
            rex.resize_split(&id, &root.id, ratio).unwrap();
        }
        // The divider is not in order with the focus that `check` waits for.
        std::thread::sleep(Duration::from_millis(100));
    });
    for toward in [Toward::Left, Toward::Right, Toward::Down, Toward::Up] {
        check(&client, &id, &format!("focus {toward:?}"), |rex, view| {
            let first = rex.focus_toward(&id, toward, false).unwrap();
            if !first {
                // At the edge: any change of the view will do.
                rex.focus_block(&id, &block_at(view, 0, 0)).unwrap();
                rex.focus_block(&id, &block_at(view, 0, 1)).unwrap();
            }
        });
    }
    check(&client, &id, "next pane", |rex, _| {
        assert!(rex.focus_step(&id, true, true).unwrap());
    });
    check(&client, &id, "zoom", |rex, view| {
        rex.zoom(&id, &block_at(view, 0, 2), true).unwrap();
    });
    check(&client, &id, "focus under a zoom", |rex, view| {
        rex.focus_block(&id, &block_at(view, 0, 1)).unwrap();
    });
    check(&client, &id, "swap", |rex, view| {
        rex.swap_blocks(&id, &block_at(view, 0, 2), &block_at(view, 0, 0))
            .unwrap();
    });
    check(&client, &id, "new window", |rex, _| {
        rex.new_window(&id, &cat, true).unwrap();
    });
    check(&client, &id, "swap between windows", |rex, view| {
        rex.swap_blocks(&id, &block_at(view, 1, 0), &block_at(view, 0, 1))
            .unwrap();
    });
    check(&client, &id, "labels", |rex, view| {
        rex.label_window(&id, &view.windows[1].id, "tests").unwrap();
        rex.label_window(&id, &view.windows[0].id, "").unwrap();
        rex.label_block(&id, &block_at(view, 0, 0), "mine").unwrap();
    });
    check(&client, &id, "move window", |rex, view| {
        rex.move_window(&id, &view.windows[1].id, Some(&view.windows[0].id))
            .unwrap();
    });
    check(&client, &id, "move pane between windows", |rex, view| {
        let (moved, anchor) = (block_at(view, 1, 1), block_at(view, 0, 0));
        rex.focus_block(&id, &moved).unwrap();
        rex.move_block(&id, &moved, &anchor, Direction::Vertical, Side::Before)
            .unwrap();
    });
    check(&client, &id, "pane to a new window", |rex, view| {
        let (moved, first) = (block_at(view, 0, 0), &view.windows[0].id);
        rex.move_block_to_new_window(&id, &moved, Some(first), true)
            .unwrap();
    });
    check(&client, &id, "back to its window", |rex, view| {
        let (moved, anchor) = (block_at(view, 0, 0), block_at(view, 1, 0));
        rex.move_block(&id, &moved, &anchor, Direction::Vertical, Side::Before)
            .unwrap();
    });
    check(&client, &id, "close pane", |rex, view| {
        let focused = view.active().unwrap().focused_block.clone().unwrap();
        rex.close_block(&id, &focused, undo).unwrap();
    });
    check(&client, &id, "close another pane", |rex, view| {
        rex.close_block(&id, &block_at(view, 1, 0), undo).unwrap();
    });
    check(&client, &id, "two new windows", |rex, _| {
        rex.new_window(&id, &cat, true).unwrap();
        rex.new_window(&id, &cat, true).unwrap();
    });
    check(&client, &id, "close the active window", |rex, view| {
        rex.close_window(&id, &view.windows[0].id, undo).unwrap();
        rex.close_window(&id, &view.windows[3].id, undo).unwrap();
    });
}

#[test]
#[ignore = "needs the rex command"]
fn a_new_pane_can_be_used_before_the_server_answers() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    let (session, first) = client.session("a", &BlockSpec::command(&["cat"]));
    let rex = &client.rex;
    let pending = rex.split(&session, &beside(&first)).unwrap();
    assert!(pending.is_pending());
    rex.input(&session, &pending, &Input::Text("early".into()))
        .unwrap();
    let second = rex.split(&session, &beside(&pending)).unwrap();
    rex.label_block(&session, &second, "third").unwrap();
    let mut terminal = rex.open_terminal(&session, &pending).unwrap();
    assert!(matches!(next(&mut terminal), TerminalOutput::Snapshot(_)));

    let created = client.update("the new pane", |update| match update {
        Update::Created { pending, block } => Some((pending, block)),
        _ => None,
    });
    assert_eq!(created.0, pending);
    client.wait("the label", |state| {
        let view = state.session(&session).unwrap();
        let labels: Vec<&str> = view.blocks().map(|block| block.label.as_str()).collect();
        labels == ["shell", "shell", "third"] && !view.blocks().any(|block| block.id.is_pending())
    });
    let view = client.server_view(&session);
    assert_eq!(view.blocks().nth(1).unwrap().id, created.1);
    // Cat repeats a line only once it is complete, but the terminal shows what is typed.
    let text = rex.text(&session, &pending).wait().unwrap();
    assert!(text.contains("early"), "{text:?}");
}

#[test]
#[ignore = "needs the rex command"]
fn a_refused_action_is_undone_and_told() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    let (session, block) = client.session("a", &BlockSpec::command(&["cat"]));
    let split = NewSplit {
        block: BlockSpec::new("com.example.nothing"),
        ..beside(&block)
    };
    let pending = client.rex.split(&session, &split).unwrap();
    client.rex.focus_block(&session, &pending).unwrap();
    let error = client.update("the refusal", |update| match update {
        Update::Failed { action, error } => Some((action, error)),
        _ => None,
    });
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(error.0, "session.new_split");
    assert_eq!(error.1.code(), Some("not_found"));
    // Nothing is said about the focus: it only failed because the pane did.
    let more = std::iter::from_fn(|| client.waiting_update());
    assert_eq!(
        more.filter(|update| matches!(update, Update::Failed { .. }))
            .count(),
        0
    );
    client.wait("the old layout", |state| {
        let view = state.session(&session).unwrap();
        view.blocks().count() == 1 && view.active().unwrap().focused_block.as_ref() == Some(&block)
    });
}

#[test]
#[ignore = "needs the rex command"]
fn a_closed_pane_comes_back_with_its_program() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    let rex = &client.rex;
    let (session, first) = client.session("a", &BlockSpec::command(&["cat"]));
    rex.split(&session, &beside(&first)).unwrap();
    rex.input(&session, &first, &Input::Text("still here".into()))
        .unwrap();
    let mut terminal = rex.open_terminal(&session, &first).unwrap();
    assert!(matches!(next(&mut terminal), TerminalOutput::Snapshot(_)));
    let programs = rex.processes(&session, &first).wait().unwrap();
    rex.close_block(&session, &first, Duration::from_secs(30))
        .unwrap();
    assert!(client.view(&session).block(&first).is_none());
    while next(&mut terminal) != TerminalOutput::Ended(None) {}

    let reopened = rex.undo_close().wait().unwrap();
    assert_eq!(reopened.block.as_ref(), Some(&first));
    client.wait("the pane", |state| state.session_of(&first).is_some());
    let text = rex.text(&session, &first).wait().unwrap();
    assert!(text.contains("still here"));
    let after = rex.processes(&session, &first).wait().unwrap();
    assert_eq!(after.child.unwrap().pid, programs.child.unwrap().pid);
    let mut terminal = rex.open_terminal(&session, &first).unwrap();
    assert!(matches!(next(&mut terminal), TerminalOutput::Snapshot(_)));

    let details = rex.describe_block(&session, &first).wait().unwrap();
    assert!(details.block.is_terminal());
    assert!(details.api["methods"]["resize"].is_object());
}

#[test]
#[ignore = "needs the rex command"]
fn a_pane_goes_to_a_new_window_with_its_program() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    let rex = &client.rex;
    let (session, first) = client.session("a", &BlockSpec::command(&["cat"]));
    let moved = rex.split(&session, &beside(&first)).unwrap();
    client.wait("the pane", |state| {
        let view = state.session(&session).unwrap();
        !view.blocks().any(|block| block.id.is_pending())
    });
    let Made::As(moved) = rex.made_block(&moved) else {
        panic!("not made");
    };
    let programs = rex.processes(&session, &moved).wait().unwrap();
    let mut terminal = rex.open_terminal(&session, &moved).unwrap();
    assert!(matches!(next(&mut terminal), TerminalOutput::Snapshot(_)));

    let window = rex
        .move_block_to_new_window(&session, &moved, None, true)
        .unwrap();
    let shown = client.view(&session);
    assert_eq!(shown.windows.len(), 2);
    assert_eq!(shown.active().unwrap().id, window);
    assert_eq!(shown.blocks().count(), 2, "the stand-in does not show");
    client.wait("the window", |_| {
        matches!(rex.made_window(&window), Made::As(_))
    });
    std::thread::sleep(Duration::from_millis(200));

    let view = client.server_view(&session);
    let blocks: Vec<_> = view.blocks().map(|block| block.id.clone()).collect();
    assert_eq!(blocks, [first, moved.clone()]);
    let after = rex.processes(&session, &moved).wait().unwrap();
    assert_eq!(after.child.unwrap().pid, programs.child.unwrap().pid);
    // The same stream still shows what is typed.
    rex.input(&session, &moved, &Input::Text("alive".into()))
        .unwrap();
    assert!(!matches!(next(&mut terminal), TerminalOutput::Ended(_)));
    assert!(
        rex.undo_close().wait().is_err(),
        "the stand-in cannot return"
    );
}
