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

    fn says(&mut self) -> Option<&'static str> {
        self.origins(|origins, _, cx| origins.says(cx).1)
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
    assert!(app.says().unwrap().contains("once it starts again"));
    assert_eq!(knock(&server.0, SITE), 403);
    app.restart_for_origins(&server);
    assert_eq!(app.says(), None);
    assert_eq!(knock(&server.0, SITE), 101);
    assert_eq!(knock(&server.0, OTHER), 403);
    let given = options(&server.0);
    assert!(given.windows(2).any(|pair| pair == ["--max-sessions", "9"]));

    app.change_settings(|settings| settings.web_origins = "".into());
    app.rest();
    assert!(app.says().unwrap().contains("once it starts again"));
    app.restart_for_origins(&server);
    assert_eq!(app.says(), None);
    assert_eq!(knock(&server.0, SITE), 403);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_server_with_origins_of_its_own_is_left_alone(cx: &mut TestAppContext) {
    if !has_private_folders("live::web_origins::a_server_with_origins_of_its_own_is_left_alone") {
        return;
    }
    let server = Started::new(&["--websocket-origin-pattern", OTHER]);
    install(NEWER, cx);
    let mut app = open(&server, cx);
    app.change_settings(|settings| settings.web_origins = SITE.into());
    run_with_a_session(&mut app);
    app.open_developer_page();
    assert!(app.says().unwrap().contains("did not start"));
    // It has started again for the newer rex, with its own ones.
    assert_eq!(knock(&server.0, OTHER), 101);
    assert_eq!(knock(&server.0, SITE), 403);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_server_started_by_hand_decides_itself(cx: &mut TestAppContext) {
    let server = Server::start();
    let mut app = TestApp::open(&server.socket(), vec![WindowMemory::default()], cx);
    run_with_a_session(&mut app);
    app.open_developer_page();
    assert_eq!(app.says(), None);
    app.change_settings(|settings| settings.web_origins = SITE.into());
    assert!(app.says().unwrap().contains("did not start"));
}
