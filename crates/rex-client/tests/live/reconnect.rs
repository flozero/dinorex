use std::time::{Duration, Instant};

use rex_client::*;

use crate::client::*;
use crate::folder::soon;
use crate::server::{Proxy, Server};

const SIZE: TermSize = TermSize {
    columns: 100,
    rows: 30,
    cell_width_px: 9,
    cell_height_px: 18,
};

fn dark() -> Theme {
    Theme {
        background: "011627".into(),
        ..Theme::default()
    }
}

#[test]
#[ignore = "needs the rex command"]
fn a_cut_resumes_without_a_new_snapshot() {
    let server = Server::start();
    let proxy = Proxy::start(&server);
    let client = Client::connect(&proxy.socket);
    let other = Client::connect(&server.socket());
    let (session, block) = client.session("a", &BlockSpec::command(&["cat"]));
    let blocks = [block.clone()];
    client.rex.own_blocks(&session, &blocks).unwrap();
    client.wait("our block", |state| state.owns(&block));
    let id = client
        .rex
        .state()
        .server
        .as_ref()
        .unwrap()
        .client_id
        .clone();
    let mut terminal = client.rex.open_terminal(&session, &block).unwrap();
    assert!(matches!(next(&mut terminal), TerminalOutput::Snapshot(_)));
    other.wait("the session", |state| state.session(&session).is_some());

    for round in 0..3 {
        proxy.cut();
        // Written while nobody listens.
        let missed = format!("missed-{round}");
        other
            .rex
            .input(&session, &block, &Input::Text(missed.clone()))
            .unwrap();
        other.rex.label_session(&session, &missed).unwrap();
        let (others, _) = read_until(&mut terminal, &missed);
        let snapshot = |part: &TerminalOutput| matches!(part, TerminalOutput::Snapshot(_));
        assert!(!others.iter().any(snapshot), "{others:?}");
        assert!(others.contains(&TerminalOutput::Reconnecting));
        assert!(others.contains(&TerminalOutput::Resumed));
        client.wait("the missed label", |state| {
            state.is_connected() && state.session(&session).unwrap().label == missed
        });
        let state = client.rex.state();
        assert_eq!(state.server.as_ref().unwrap().client_id, id);
        assert!(state.owns(&block));
    }
}

#[test]
#[ignore = "needs the rex command"]
fn a_size_and_a_theme_lost_in_a_cut_are_asked_again() {
    let server = Server::start();
    let proxy = Proxy::start(&server);
    let client = Client::connect(&proxy.socket);
    let (session, block) = client.session("a", &BlockSpec::command(&["cat"]));
    let blocks = [block.clone()];
    client.rex.own_blocks(&session, &blocks).unwrap();
    client.wait("our block", |state| state.owns(&block));
    let id = |state: &State| state.server.as_ref().unwrap().client_id.clone();
    let before = id(&client.rex.state());
    let witness = Client::connect(&server.socket());
    let mut terminal = witness.rex.open_terminal(&session, &block).unwrap();

    proxy.mute();
    client.rex.resize_terminal(&session, &block, SIZE).unwrap();
    client.rex.set_theme(&session, &block, &dark()).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    proxy.cut();
    client.wait("the loss", |state| !state.is_connected());
    client.wait("the connection", State::is_connected);
    assert_eq!(id(&client.rex.state()), before, "not resumed");
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        let size = client.rex.terminal_size(&session, &block).wait().unwrap();
        if (size.columns, size.rows) == (100, 30) {
            break;
        }
        assert!(Instant::now() < end, "{size:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
    while crate::terminal::background(&mut terminal) != "011627" {}
}

#[test]
#[ignore = "needs the rex command"]
fn keys_for_a_new_pane_are_not_kept_over_a_cut() {
    let server = Server::start();
    let proxy = Proxy::start(&server);
    let client = Client::connect(&proxy.socket);
    let (session, block) = client.session("a", &BlockSpec::command(&["cat"]));
    let split = crate::panes::beside(&block);

    proxy.mute();
    let pending = client.rex.split(&session, &split).unwrap();
    let old = Input::Text("old".into());
    client.rex.input(&session, &pending, &old).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    proxy.cut();
    let error = client.update("the lost key", |update| match update {
        Update::Failed { action, error, .. } => Some((action, error)),
        _ => None,
    });
    assert_eq!(error, ("block.event".into(), Error::NotConnected));
    let new = Input::Text("new".into());
    client.rex.input(&session, &pending, &new).unwrap();
    let mut terminal = client.rex.open_terminal(&session, &pending).unwrap();
    assert!(matches!(next(&mut terminal), TerminalOutput::Snapshot(_)));
    client.rex.input(&session, &pending, &new).unwrap();
    // The first one can be in the snapshot, or come after it.
    let text = || client.rex.text(&session, &pending).wait().unwrap();
    soon("both", || text().trim().len() >= "newnew".len());
    assert_eq!(text().trim(), "newnew");
}

#[test]
#[ignore = "needs the rex command"]
fn a_new_pane_asked_during_a_cut_is_made_once() {
    let server = Server::start();
    let proxy = Proxy::start(&server);
    let client = Client::connect(&proxy.socket);
    let witness = Client::connect(&server.socket());
    let (session, block) = client.session("a", &BlockSpec::command(&["cat"]));
    let mut asked = 1;
    for delay in 0..20 {
        client.wait("the connection", State::is_connected);
        if client
            .rex
            .split(&session, &crate::panes::beside(&block))
            .is_ok()
        {
            asked += 1;
        }
        // Before, while and after the server works on it.
        std::thread::sleep(Duration::from_micros(delay * 150));
        proxy.cut();
        client.wait("the answer", |state| {
            let view = state.session(&session).unwrap();
            state.is_connected() && !view.blocks().any(|block| block.id.is_pending())
        });
        assert_eq!(witness.server_view(&session).blocks().count(), asked);
    }
}

#[test]
#[ignore = "needs the rex command"]
fn a_restarted_server_is_found_again() {
    let mut server = Server::start();
    let client = Client::connect(&server.socket());
    let (session, block) = client.session("a", &BlockSpec::command(&["cat"]));
    let blocks = [block.clone()];
    client.rex.own_blocks(&session, &blocks).unwrap();
    client.rex.resize_terminal(&session, &block, SIZE).unwrap();
    client.rex.set_theme(&session, &block, &dark()).unwrap();
    client.wait("our block", |state| state.owns(&block));
    let mut terminal = client.rex.open_terminal(&session, &block).unwrap();
    assert!(matches!(next(&mut terminal), TerminalOutput::Snapshot(_)));

    server.stop();
    client.wait("the loss", |state| {
        matches!(state.connection, ConnectionState::Reconnecting { .. })
    });
    // The screen stays, but nothing can be done.
    assert!(client.rex.state().session(&session).is_some());
    let input = Input::Text("lost".into());
    let refused = client.rex.input(&session, &block, &input);
    assert_eq!(refused, Err(Error::NotConnected));
    std::thread::sleep(Duration::from_millis(1500));
    let start = Instant::now();
    server.run();
    client.wait("the server", State::is_connected);
    println!("connected again after {:?}", start.elapsed());

    client.wait("our block again", |state| state.owns(&block));
    let (mut fresh, mut sized, mut themed) = (false, false, false);
    while !(sized && themed) {
        match next(&mut terminal) {
            TerminalOutput::Snapshot(_) => fresh = true,
            TerminalOutput::Resize(size) => sized = fresh && size.cols == SIZE.columns,
            TerminalOutput::Theme(theme) => {
                themed = fresh && theme.background.as_deref() == Some("011627");
            }
            TerminalOutput::Ended(error) => panic!("ended: {error:?}"),
            _ => {}
        }
    }
}

#[test]
#[ignore = "needs the rex command"]
fn waits_for_a_server_that_is_not_there() {
    let mut server = Server::start();
    server.stop();
    let options = Options {
        address: server.socket().into(),
        ..Options::default()
    };
    let (rex, _updates) = Rex::start(options).unwrap();
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        let state = rex.state();
        if let ConnectionState::Reconnecting { error, .. } = &state.connection {
            assert_eq!(*error, Error::ServerNotRunning);
            break;
        }
        assert!(Instant::now() < end);
    }
    server.run();
    rex.retry_now();
    while !rex.state().is_connected() {
        assert!(Instant::now() < end);
    }
    rex.close();
    assert_eq!(rex.state().connection, ConnectionState::Closed);
}

#[test]
#[ignore = "needs the rex command"]
fn closing_right_after_the_start_works() {
    let server = Server::start();
    for _ in 0..20 {
        let options = Options {
            address: server.socket().into(),
            ..Options::default()
        };
        let (rex, _updates) = Rex::start(options).unwrap();
        let start = Instant::now();
        rex.close();
        assert_eq!(rex.state().connection, ConnectionState::Closed);
        assert!(start.elapsed() < Duration::from_millis(200));
    }
}

/// With the waits of a user: they get longer for a host that closes at once, not on a bad network.
#[test]
#[ignore = "needs the rex command"]
fn a_connection_that_worked_comes_back_soon() {
    let server = Server::start();
    let proxy = Proxy::start(&server);
    let start = |same_computer| {
        let client = Client::start(Options {
            address: proxy.socket.as_path().into(),
            same_computer,
            ..Options::default()
        });
        client.wait("the connection", State::is_connected);
        client
    };
    let cut = |client: &Client| {
        proxy.cut();
        let start = Instant::now();
        client.wait("the loss", |state| !state.is_connected());
        client.wait("the way back", State::is_connected);
        start.elapsed()
    };
    let soon = Duration::from_secs(1);

    let far = start(false);
    let at_once: Vec<_> = (0..4).map(|_| cut(&far)).collect();
    assert!(at_once[3] > 2 * soon - soon / 10, "{at_once:?}");
    for _ in 0..2 {
        std::thread::sleep(Waits::default().worked + soon / 10);
        assert!(cut(&far) < soon);
    }
    drop(far);

    let near = start(true);
    for _ in 0..6 {
        assert!(cut(&near) < soon);
    }
}

/// The server pings after two minutes. Takes four: run it alone.
#[test]
#[ignore = "slow, and needs the rex command"]
fn stays_connected_when_nothing_happens() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    let (session, block) = client.session("a", &BlockSpec::command(&["cat"]));
    let mut terminal = client.rex.open_terminal(&session, &block).unwrap();
    assert!(matches!(next(&mut terminal), TerminalOutput::Snapshot(_)));
    let end = Instant::now() + Duration::from_secs(240);
    while Instant::now() < end {
        assert!(client.rex.state().is_connected());
        let output = terminal.try_recv();
        assert!(output != Some(TerminalOutput::Reconnecting));
        std::thread::sleep(Duration::from_millis(200));
    }
    let input = Input::Text("awake".into());
    client.rex.input(&session, &block, &input).unwrap();
    read_until(&mut terminal, "awake");
}

/// The server keeps a cut stream to resume it. A new reader must not wait for the end of that.
#[track_caller]
fn starts_soon(terminal: &mut TerminalStream) {
    let start = Instant::now();
    while !matches!(next(terminal), TerminalOutput::Snapshot(_)) {}
    assert!(start.elapsed() < Duration::from_secs(3));
}

#[test]
#[ignore = "needs the rex command"]
fn a_reader_can_come_during_a_cut() {
    let server = Server::start();
    let proxy = Proxy::start(&server);
    let client = Client::connect(&proxy.socket);
    let (session, block) = client.session("a", &BlockSpec::command(&["cat"]));
    let open = || client.rex.open_terminal(&session, &block).unwrap();
    for stays in [true, false] {
        let mut first = open();
        starts_soon(&mut first);
        client.wait("the connection", State::is_connected);
        proxy.cut();
        while next(&mut first) != TerminalOutput::Reconnecting {}
        let first = stays.then_some(first);
        std::thread::sleep(Duration::from_millis(50));
        starts_soon(&mut open());
        drop(first);
    }
}

#[test]
#[ignore = "needs the rex command"]
fn a_reader_can_come_while_the_stream_opens() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    let (session, block) = client.session("a", &BlockSpec::command(&["cat"]));
    let open = || client.rex.open_terminal(&session, &block).unwrap();
    for delay in 0..40 {
        let first = open();
        std::thread::sleep(Duration::from_micros(delay * 50));
        starts_soon(&mut open());
        drop(first);
    }
}
