//! The web pages that can use the server of this computer. A server of its own says who gets in.

use super::idle_server::{NEWER, install, open, run_of, run_with_a_session};
use super::*;
use crate::actions::Call;
use crate::core::server_process::Process;
use crate::settings::Origins;
use serde_json::json;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;

const SITE: &str = "https://a.example";
const OTHER: &str = "https://b.example";

/// What the server answers to a page of this site: 101 when it can use it.
fn knock(server: &Server, origin: &str) -> u16 {
    let mut stream = UnixStream::connect(server.socket()).unwrap();
    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    let request = format!(
        "GET /api/control HTTP/1.1\r\nHost: rex\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
         Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: AAAAAAAAAAAAAAAAAAAAAA==\r\n\
         Origin: {origin}\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).unwrap();
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer).unwrap();
    answer.split(' ').nth(1).unwrap().parse().unwrap()
}

fn options(server: &Server) -> Vec<String> {
    let rex = TestApp::other(server);
    let status = rex.call("server.status", json!({}));
    let pid = status.wait().unwrap()["pid"].as_u64().unwrap();
    let process = Process::read(pid as u32).unwrap();
    process.options(&server.socket()).unwrap()
}

impl TestApp<'_> {
    fn open_developer_page(&mut self) {
        let page = Call::from("client.settings").with("page", "developer");
        self.workspace(0, |workspace, window, cx| {
            assert!(actions::perform(workspace, &page, window, cx).is_ok());
        });
        self.rest();
    }

    fn origins<T>(
        &mut self,
        run: impl FnOnce(&mut Origins, &mut Window, &mut Context<Origins>) -> T,
    ) -> T {
        self.workspace(0, |workspace, window, cx| {
            let screen = workspace.settings().expect("the settings").clone();
            let origins = screen.read(cx).origins().clone();
            origins.update(cx, |origins, cx| run(origins, window, cx))
        })
    }

    fn says(&mut self) -> Option<String> {
        self.origins(|origins, _, cx| origins.says(cx).1)
    }

    fn asks(&mut self) -> Option<String> {
        self.workspace(0, |workspace, _, cx| {
            let screen = workspace.settings().expect("the settings");
            Some(screen.read(cx).asks()?.to_string())
        })
    }

    fn allowed(&mut self) -> String {
        self.cx
            .update(|cx| Settings::get(cx).web_origins.to_string())
    }

    /// Restarts from the page, and answers its question.
    fn restart_for_origins(&mut self, server: &Started) {
        let first = run_of(&TestApp::other(&server.0));
        self.origins(|origins, window, cx| origins.press_restart(window, cx));
        self.rest();
        assert_eq!(run_of(&TestApp::other(&server.0)), first, "it asks before");
        self.key(0, "enter");
        self.wait("the next run", |state| {
            let run = state.server.as_ref().map(|server| &server.instance_id);
            state.is_connected() && json!(run) != first
        });
        self.rest();
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn an_allowed_site_gets_in_until_it_is_deleted(cx: &mut TestAppContext) {
    if !has_private_folders("live::web_origins::an_allowed_site_gets_in_until_it_is_deleted") {
        return;
    }
    let server = Started::new(&["--max-sessions", "9"]);
    let mut app = open(&server, cx);
    run_with_a_session(&mut app);
    app.open_developer_page();
    assert_eq!(app.says(), None);
    app.origins(|origins, window, cx| origins.type_one("*", window, cx));
    assert!(app.origins(|origins, _, cx| origins.says(cx).0.is_some()));
    assert_eq!(app.says(), None, "nothing is allowed");

    app.origins(|origins, window, cx| origins.type_one("https://a.example/", window, cx));
    app.rest();
    assert!(
        app.says()
            .unwrap()
            .contains("does not allow https://a.example yet")
    );
    assert_eq!(knock(&server.0, SITE), 403);
    app.restart_for_origins(&server);
    assert_eq!(app.says(), None);
    assert_eq!(knock(&server.0, SITE), 101);
    assert_eq!(knock(&server.0, OTHER), 403);
    let given = options(&server.0);
    assert!(given.windows(2).any(|pair| pair == ["--max-sessions", "9"]));

    app.change_settings(|settings| settings.web_origins = "".into());
    app.rest();
    assert!(
        app.says()
            .unwrap()
            .contains("still allows https://a.example")
    );
    app.restart_for_origins(&server);
    assert_eq!(app.says(), None);
    assert_eq!(knock(&server.0, SITE), 403);
}

/// dinorex cannot tell who gave an origin that is not in the list. It says it, and the list wins
/// once the user says so.
#[gpui::test]
#[ignore = "needs the rex command"]
fn the_list_replaces_the_origins_of_the_server(cx: &mut TestAppContext) {
    if !has_private_folders("live::web_origins::the_list_replaces_the_origins_of_the_server") {
        return;
    }
    let server = Started::new(&["--websocket-origin-pattern", OTHER]);
    let first = run_of(&TestApp::other(&server.0));
    install(NEWER, cx);
    let mut app = open(&server, cx);
    // Not by itself: someone may need it.
    assert_eq!(run_with_a_session(&mut app), first);
    app.open_developer_page();
    assert!(
        app.says()
            .unwrap()
            .contains("still allows https://b.example")
    );
    assert_eq!(knock(&server.0, OTHER), 101);
    app.restart_for_origins(&server);
    assert_eq!(app.says(), None);
    assert_eq!(knock(&server.0, OTHER), 403);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_restart_asks_without_a_session_too(cx: &mut TestAppContext) {
    if !has_private_folders("live::web_origins::a_restart_asks_without_a_session_too") {
        return;
    }
    let server = Started::new(&[]);
    let mut app = open(&server, cx);
    let first = run_with_a_session(&mut app);
    app.open_developer_page();
    app.change_settings(|settings| settings.web_origins = SITE.into());
    let session = app.state().sessions[0].id.clone();
    let rex = TestApp::other(&server.0);
    rex.call("session.destroy", json!({"session_id": session}))
        .wait()
        .unwrap();
    app.wait("no session", |state| state.sessions.is_empty());
    app.origins(|origins, window, cx| origins.press_restart(window, cx));
    app.rest();
    assert!(app.asks().unwrap().contains("only https://a.example"));
    app.key(0, "escape");
    app.rest();
    assert_eq!(run_of(&rex), first);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_whole_domain_needs_a_second_yes(cx: &mut TestAppContext) {
    const ALL: &str = "https://*.github.io";
    let server = Server::start();
    let mut app = TestApp::open(&server.socket(), vec![WindowMemory::default()], cx);
    run_with_a_session(&mut app);
    app.open_developer_page();
    for (answer, allowed) in [("escape", ""), ("enter", ALL)] {
        app.origins(|origins, window, cx| origins.type_one(ALL, window, cx));
        app.rest();
        assert!(app.asks().unwrap().contains("a site under github.io"));
        assert_eq!(app.allowed(), "", "not before the answer");
        app.key(0, answer);
        app.rest();
        assert_eq!(app.allowed(), allowed);
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_server_started_by_hand_decides_itself(cx: &mut TestAppContext) {
    let server = Server::with(&["--websocket-origin-pattern", OTHER]);
    let mut app = TestApp::open(&server.socket(), vec![WindowMemory::default()], cx);
    run_with_a_session(&mut app);
    app.open_developer_page();
    // Such as the last one that the user has deleted.
    let says = app.says().unwrap();
    assert!(says.contains("still allows https://b.example"), "{says}");
    assert!(says.contains("did not start it"), "{says}");
    app.change_settings(|settings| settings.web_origins = OTHER.into());
    assert_eq!(app.says(), None);
}
