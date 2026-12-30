//! A server that nobody uses starts again when a newer `rex` is installed. Any other is left alone.

use super::two_hosts::tab_on;
use super::*;
use crate::core::server;
use crate::settings::compatibility::Version;
use serde_json::{Value, json};

pub const NEWER: &str = "2999-01-01T00:00:00Z";
const OLDER: &str = "2000-01-01T00:00:00Z";

pub fn install(built_at: &str, cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(Version::built_at(built_at)));
}

fn status(rex: &Rex) -> Value {
    rex.call("server.status", json!({})).wait().unwrap()
}

/// Which run of the server this is.
pub fn run_of(rex: &Rex) -> Value {
    status(rex)["instance_id"].clone()
}

/// The run that the app sees at the end, with its first session.
pub fn run_with_a_session(app: &mut TestApp) -> Value {
    app.wait("the first session", |state| {
        state.is_connected() && !state.sessions.is_empty()
    });
    app.rest();
    let state = app.state();
    assert_eq!(state.sessions.len(), 1);
    json!(state.server.unwrap().instance_id)
}

pub fn open<'a>(server: &Started, cx: &'a mut TestAppContext) -> TestApp<'a> {
    TestApp::open(&server.0.socket(), vec![WindowMemory::default()], cx)
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn an_idle_server_starts_again_once_for_a_newer_rex(cx: &mut TestAppContext) {
    if !has_private_folders("live::idle_server::an_idle_server_starts_again_once_for_a_newer_rex") {
        return;
    }
    let server = Started::new(&["--max-sessions", "9"]);
    let first = run_of(&TestApp::other(&server.0));
    install(NEWER, cx);
    let mut app = open(&server, cx);
    let second = run_with_a_session(&mut app);
    assert_ne!(second, first);
    assert_eq!(app.notice(0), None);

    // It kept its options.
    let rex = TestApp::other(&server.0);
    for _ in 1..9 {
        rex.create_session(None, &cat()).wait().unwrap();
    }
    assert!(rex.create_session(None, &cat()).wait().is_err());

    // The version is still the same, but this launch has had its try.
    drop(rex);
    for command in [&["stop", "--discard"][..], &["start"]] {
        let (name, options) = command.split_first().unwrap();
        assert!(server.rex(name).args(options).status().unwrap().success());
    }
    app.wait("the next run, without a session", |state| {
        let run = state.server.as_ref().map(|server| &server.instance_id);
        state.is_connected() && state.sessions.is_empty() && json!(run) != second
    });
    let third = run_of(&TestApp::other(&server.0));
    app.rest_for(Duration::from_secs(1));
    assert_eq!(json!(app.state().server.unwrap().instance_id), third);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_server_with_a_session_is_left_alone(cx: &mut TestAppContext) {
    if !has_private_folders("live::idle_server::a_server_with_a_session_is_left_alone") {
        return;
    }
    let server = Started::new(&[]);
    let rex = TestApp::other(&server.0);
    let (first, (session, _)) = (run_of(&rex), session(&rex, 1));
    drop(rex);
    install(NEWER, cx);
    let mut app = open(&server, cx);
    assert_eq!(run_with_a_session(&mut app), first);
    assert!(app.state().session(&session).is_some());
    assert_eq!(app.notice(0), None);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_server_with_another_client_is_left_alone(cx: &mut TestAppContext) {
    if !has_private_folders("live::idle_server::a_server_with_another_client_is_left_alone") {
        return;
    }
    let server = Started::new(&[]);
    let rex = TestApp::other(&server.0);
    let first = run_of(&rex);
    install(NEWER, cx);
    let mut app = open(&server, cx);
    assert_eq!(run_with_a_session(&mut app), first);
    assert_eq!(run_of(&rex), first);
    assert_eq!(app.notice(0), None);
    // The server refuses too, whatever the app thinks.
    let stop = rex.call("server.stop", json!({"if_idle": true})).wait();
    assert!(matches!(stop, Err(Error::Server { status: 409, .. })));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_same_or_an_unknown_version_changes_nothing(cx: &mut TestAppContext) {
    if !has_private_folders("live::idle_server::the_same_or_an_unknown_version_changes_nothing") {
        return;
    }
    let server = Started::new(&[]);
    let first = run_of(&TestApp::other(&server.0));
    install(OLDER, cx);
    let mut app = open(&server, cx);
    assert_eq!(run_with_a_session(&mut app), first);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_server_of_another_computer_is_left_alone(cx: &mut TestAppContext) {
    if !has_private_folders("live::idle_server::a_server_of_another_computer_is_left_alone") {
        return;
    }
    let server = Started::new(&[]);
    let first = run_of(&TestApp::other(&server.0));
    install(NEWER, cx);
    let options = Options {
        same_computer: false,
        ..options(&server.0.socket())
    };
    let mut app = TestApp::open_with(options, None, vec![WindowMemory::default()], cx);
    assert_eq!(run_with_a_session(&mut app), first);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_server_that_no_command_left_running_is_left_alone(cx: &mut TestAppContext) {
    if !has_private_folders(
        "live::idle_server::a_server_that_no_command_left_running_is_left_alone",
    ) {
        return;
    }
    let server = Server::start();
    let first = run_of(&TestApp::other(&server));
    install(NEWER, cx);
    let mut app = TestApp::open(&server.socket(), vec![WindowMemory::default()], cx);
    assert_eq!(run_with_a_session(&mut app), first);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_server_with_other_folders_is_left_alone(cx: &mut TestAppContext) {
    if !has_private_folders("live::idle_server::a_server_with_other_folders_is_left_alone") {
        return;
    }
    let server = Started(Server::prepare(&[]));
    let mut start = server.rex("start");
    start.env("XDG_CONFIG_HOME", server.0.folder.join("other"));
    assert!(start.status().unwrap().success());
    let first = run_of(&TestApp::other(&server.0));
    install(NEWER, cx);
    let mut app = open(&server, cx);
    assert_eq!(run_with_a_session(&mut app), first);
}

/// Another server runs a terminal on this one, and has gone without a word.
#[gpui::test]
#[ignore = "needs the rex command"]
fn a_terminal_of_a_lost_server_keeps_its_server(cx: &mut TestAppContext) {
    if !has_private_folders("live::idle_server::a_terminal_of_a_lost_server_keeps_its_server") {
        return;
    }
    let (server, mut other) = (Started::new(&[]), Server::start());
    let theirs = TestApp::other(&other);
    let (session, _) = session(&theirs, 1);
    tab_on(&theirs, &session, &server.0, &["cat"]);
    drop(theirs);
    other.kill();

    let rex = TestApp::other(&server.0);
    let is_alone = || {
        let clients = rex.call("client.list", json!({})).wait().unwrap();
        let clients = clients["clients"].as_array().unwrap().iter();
        let connected = clients.filter(|client| client["connection_state"] == "connected");
        connected.count() == 1
    };
    let end = Instant::now() + PATIENCE;
    while !is_alone() {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(50));
    }
    let first = run_of(&rex);
    assert_eq!(status(&rex)["session_count"], 1, "it counts the terminal");
    let stop = rex.call("server.stop", json!({"if_idle": true})).wait();
    assert!(matches!(stop, Err(Error::Server { status: 409, .. })));
    drop(rex);
    install(NEWER, cx);
    let mut app = open(&server, cx);
    app.wait("the first session", |state| !state.sessions.is_empty());
    app.rest();
    assert_eq!(run_of(&TestApp::other(&server.0)), first);
}

#[test]
#[ignore = "needs the rex command"]
fn a_server_comes_back_when_it_is_slow_or_refuses_an_option() {
    if !has_private_folders(
        "live::idle_server::a_server_comes_back_when_it_is_slow_or_refuses_an_option",
    ) {
        return;
    }
    let started = Started::new(&[]);
    let socket = started.0.socket();
    let now = || {
        let status = status(&TestApp::other(&started.0));
        (
            status["pid"].as_u64().unwrap() as u32,
            status["instance_id"].clone(),
        )
    };
    let (pid, first) = now();
    let stop = {
        let mut stop = started.rex("stop");
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(1));
            assert!(stop.status().unwrap().success());
        })
    };
    // Until then the command finds it running, and would do nothing.
    assert_eq!(server::start_after(pid, &socket, &[]), Ok(None));
    stop.join().unwrap();
    let (pid, second) = now();
    assert_ne!(second, first);

    assert!(started.rex("stop").status().unwrap().success());
    let options = ["--no-such-option".to_owned()];
    let news = server::start_after(pid, &socket, &options).unwrap();
    assert!(news.unwrap().contains("without its options"));
    assert_ne!(now().1, second);
}

/// Longer than the server itself can take to stop: the app that quits must not leave it stopped.
#[test]
#[ignore = "needs the rex command"]
fn quitting_waits_for_a_slow_restart() {
    if !has_private_folders("live::idle_server::quitting_waits_for_a_slow_restart") {
        return;
    }
    let started = Started::new(&[]);
    let socket = started.0.socket();
    let status = status(&TestApp::other(&started.0));
    let (pid, first) = (
        status["pid"].as_u64().unwrap() as u32,
        &status["instance_id"],
    );
    // It gives up, and the server stops later.
    let slow = r#"case "$*" in
    *"server stop") sleep 25; (sleep 10; real "$@") >/dev/null 2>&1 & echo "too slow" >&2; exit 1 ;;
    esac
    real "$@""#;
    stand_in(&started.0, slow);
    let running = server::Running::new();
    let (sender, ended) = std::sync::mpsc::channel();
    let restart = std::thread::spawn(move || {
        sender
            .send(server::restart(Some(pid), &socket, &[]))
            .unwrap();
        drop(running);
    });
    server::Running::wait_for_all();
    let done = ended.try_recv();
    restart.join().unwrap();
    // The end of the test stops it with the real one.
    stand_in(&started.0, r#"real "$@""#);
    assert_eq!(done, Ok(Ok(None)), "the app would have left it stopped");
    assert_ne!(run_of(&TestApp::other(&started.0)), *first);
}
