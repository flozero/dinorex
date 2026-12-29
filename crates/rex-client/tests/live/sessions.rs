use rex_client::*;

use crate::client::*;
use crate::server::{Proxy, Server};

#[test]
#[ignore = "needs the rex command"]
fn two_clients_see_the_same_sessions() {
    let server = Server::start();
    let one = Client::connect(&server.socket());
    let two = Client::connect(&server.socket());
    let cat = BlockSpec::command(&["cat"]);
    let (a, _) = one.session("a", &cat);
    let (b, _) = one.session("b", &cat);
    two.wait("both sessions", |state| state.sessions.len() == 2);

    one.rex.label_session(&a, "renamed").unwrap();
    assert_eq!(one.view(&a).label, "renamed");
    two.wait("the label", |state| {
        state.session(&a).unwrap().label == "renamed"
    });

    one.rex.move_session(&b, Some(&a)).unwrap();
    assert_eq!(one.rex.state().sessions[0].id, b);
    two.wait("the order", |state| state.sessions[0].id == b);

    let window = one.view(&a).windows[0].id.clone();
    one.rex
        .transfer_window(&a, &window, &b, None, true)
        .unwrap();
    assert!(one.view(&a).windows.is_empty());
    assert_eq!(one.view(&b).active_window, Some(window.clone()));
    two.wait("the moved window", |state| {
        state.session(&b).unwrap().active_window == Some(window.clone())
    });

    one.rex
        .close_session(&b, std::time::Duration::ZERO)
        .unwrap();
    assert!(one.rex.state().session(&b).is_none());
    two.wait("the end of b", |state| state.session(&b).is_none());
}

#[test]
#[ignore = "needs the rex command"]
fn a_refused_session_move_goes_back() {
    let server = Server::start();
    let proxy = Proxy::start(&server);
    let client = Client::connect(&proxy.socket);
    let cat = BlockSpec::command(&["cat"]);
    let (a, _) = client.session("a", &cat);
    client.session("b", &cat);
    let nowhere = SessionId::new("session:nowhere");
    proxy.hold();
    client.rex.move_session(&a, Some(&nowhere)).unwrap();
    assert_eq!(client.rex.state().sessions[1].id, a);
    proxy.release();
    client.update("the refusal", |update| {
        matches!(update, Update::Failed { .. }).then_some(())
    });
    assert_eq!(client.rex.state().sessions[0].id, a);
}

#[test]
#[ignore = "needs the rex command"]
fn a_closed_session_can_come_back() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    let (session, block) = client.session("a", &BlockSpec::command(&["cat"]));
    let undo = std::time::Duration::from_secs(30);
    client.rex.close_session(&session, undo).unwrap();
    assert!(client.rex.state().sessions.is_empty());
    let reopened = client.rex.undo_close().wait().unwrap();
    assert_eq!(reopened.session, session);
    client.wait("the session", |state| state.session_of(&block).is_some());
}

#[test]
#[ignore = "needs the rex command"]
fn follows_the_status_of_programs() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    let output = [
        r"\033]0;my title\007",
        r"\033]7;file://host/some/folder\033\\",
        r"\033]7501;state=working:msg=QnVpbGQ=\033\\",
        r"\033]9;4;1;42\033\\",
        r"\007",
        r"\033]777;notify;Title;Body\033\\",
    ];
    let (_, block) = client.session("a", &printing(&output.concat()));
    let status = |state: &State| state.blocks.get(&block).cloned().unwrap_or_default();
    client.wait("the progress", |state| status(state).progress.is_some());
    client.wait("the title", |state| status(state).title == "my title");
    client.wait("the program", |state| status(state).process.is_some());
    let last = status(&client.rex.state());
    assert_eq!(last.pwd.as_deref(), Some("file://host/some/folder"));
    assert_eq!(last.programs[0].state, ProgramState::Working);
    assert_eq!(last.programs[0].msg.as_deref(), Some("Build"));
    client.block_event("the bell", |event| {
        (event == BlockEvent::Bell).then_some(())
    });
    let notification = client.block_event("the notification", |event| match event {
        BlockEvent::Notification { title, body } => Some((title, body)),
        _ => None,
    });
    assert_eq!(notification, ("Title".into(), "Body".into()));

    // A client that comes later reads the same status.
    let late = Client::connect(&server.socket());
    late.wait("the same status", |state| {
        let status = status(state);
        status.title == "my title" && status.programs.len() == 1 && status.pwd.is_some()
    });
}

#[test]
#[ignore = "needs the rex command"]
fn copies_reach_the_client_whatever_their_size() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    client.session("small", &printing(r"\033]52;c;aGVsbG8=\033\\"));
    let copied = |event| match event {
        BlockEvent::Copied(text) => Some(text),
        _ => None,
    };
    assert_eq!(client.block_event("the small copy", copied), "hello");

    let script = "sleep 0.3; printf '\\033]52;c;'; head -c 600000 /dev/zero | tr '\\0' x \
                  | base64 -w0; printf '\\033\\\\'; exec cat";
    client.session("large", &BlockSpec::command(&["sh", "-c", script]));
    let text = client.block_event("the large copy", copied);
    assert_eq!(text.len(), 600_000);
}

#[test]
#[ignore = "needs the rex command"]
fn older_revisions_still_work() {
    let server = Server::start();
    for revision in [0, 31] {
        let client = Client::with_revision(&server.socket(), revision);
        let used = client.rex.state().server.as_ref().unwrap().api_revision;
        assert_eq!(used, revision);
        let (session, block) = client.session("old", &BlockSpec::command(&["cat"]));
        let view = client.view(&session);
        assert!(view.block(&block).unwrap().is_terminal());
        let mut terminal = client.rex.open_terminal(&session, &block).unwrap();
        assert!(matches!(next(&mut terminal), TerminalOutput::Snapshot(_)));
        let new = client
            .rex
            .split(&session, &crate::panes::beside(&block))
            .unwrap();
        client
            .rex
            .input(&session, &new, &Input::Text("typed".into()))
            .unwrap();
        client.wait("the pane", |state| {
            state.session(&session).unwrap().blocks().count() == 2
                && state.session(&session).unwrap().revision > view.revision
        });
        client
            .rex
            .close_session(&session, std::time::Duration::ZERO)
            .unwrap();
        client.wait("the end", |state| state.sessions.is_empty());
    }
}

#[test]
#[ignore = "needs the rex command"]
fn leaving_gives_the_blocks_back_at_once() {
    let server = Server::start();
    let one = Client::connect(&server.socket());
    let two = Client::connect(&server.socket());
    let (session, block) = one.session("a", &BlockSpec::command(&["cat"]));
    two.wait("the session", |state| state.session(&session).is_some());
    let blocks = [block.clone()];
    two.rex.own_blocks(&session, &blocks).unwrap();
    two.wait("our block", |state| state.owns(&block));
    one.rex.own_blocks(&session, &blocks).unwrap();
    one.wait("our block", |state| state.owns(&block));
    let start = std::time::Instant::now();
    drop(one);
    two.wait("the block back", |state| state.owns(&block));
    assert!(start.elapsed() < std::time::Duration::from_secs(2));
}
