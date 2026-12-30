//! A server that nobody uses starts again when a newer `rex` is installed. Any other is left alone.

use super::*;
use crate::settings::compatibility::Version;
use serde_json::{Value, json};

const NEWER: &str = "2999-01-01T00:00:00Z";
const OLDER: &str = "2000-01-01T00:00:00Z";

fn install(built_at: &str, cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(Version::built_at(built_at)));
}

/// Which run of the server this is.
fn run_of(rex: &Rex) -> Value {
    let status = rex.call("server.status", json!({})).wait().unwrap();
    status["instance_id"].clone()
}

/// The run that the app sees at the end, with its first session.
fn run_with_a_session(app: &mut TestApp) -> Value {
    app.wait("the first session", |state| {
        state.is_connected() && !state.sessions.is_empty()
    });
    app.rest();
    let state = app.state();
    assert_eq!(state.sessions.len(), 1);
    json!(state.server.unwrap().instance_id)
}

fn open<'a>(server: &Started, cx: &'a mut TestAppContext) -> TestApp<'a> {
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
