//! The whole app in windows that nobody sees, with a Rex server of its own for each test.
//!
//! `cargo test -p dinorex -- --ignored`

#[path = "../../rex-client/tests/live/server.rs"]
#[allow(dead_code)]
mod server;

mod activity;
mod agents;
mod arrange;
mod blocks;
mod clipboard;
mod drops;
mod files;
mod find_and_copy;
mod floating;
mod gestures;
mod held_keys;
mod hints;
mod hosts;
mod idle_server;
mod keys;
mod links;
mod palette;
mod quick_terminal;
mod remote;
mod settings;
mod sound;
mod tunnels;
mod two_hosts;
mod web_origins;
mod welcome;

use crate::actions;
use crate::core::Core;
use crate::shell::Shell;
use crate::windows::{self, Memory, WindowMemory};
use crate::workspace::{Closing, Workspace};
use dinorex_ui::{AnimationStyle, ConfirmClose, Settings};
use gpui::{AnyWindowHandle, Context, Entity, TestAppContext, Window};
use rex_client::*;
use server::Proxy;
pub use server::Server;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const PATIENCE: Duration = Duration::from_secs(10);

/// One of the windows, by the order they were opened in.
pub type Place = usize;

pub struct TestApp<'a> {
    cx: &'a mut TestAppContext,
    core: Entity<Core>,
    windows: Vec<AnyWindowHandle>,
}

impl<'a> TestApp<'a> {
    /// Opens one window for each of these.
    pub fn open(socket: &Path, windows: Vec<WindowMemory>, cx: &'a mut TestAppContext) -> Self {
        Self::open_with(options(socket), None, windows, cx)
    }

    /// `file`: the shortcuts of the app.
    fn open_with(
        options: Options,
        file: Option<PathBuf>,
        windows: Vec<WindowMemory>,
        cx: &'a mut TestAppContext,
    ) -> Self {
        // The client and the terminals have threads of their own.
        cx.executor().allow_parking();
        let Address::Socket(socket) = &options.address else {
            panic!("the tests have a server here");
        };
        let copies = socket.with_file_name("copies");
        let core = cx.update(|cx| {
            let settings = Settings {
                animation: AnimationStyle::Off,
                allow_remote_control: true,
                ..Settings::default()
            };
            dinorex_ui::init(settings, cx);
            dinorex_term_view::init(cx);
            crate::drag::init(cx);
            let places = crate::files::Places {
                downloads: copies.join("downloads"),
                drags: copies.join("drags"),
            };
            crate::files::init(places, cx);
            crate::tunnels::init(cx);
            crate::sound::init(cx);
            let tool = crate::agents::Tool::of_home(copies.join("home"));
            crate::agents::init(tool, Some(copies.join("kept")), cx);
            let core = Core::start(options, Default::default(), cx).unwrap();
            let hosts = crate::hosts::File::at(Some(copies.with_file_name("hosts.json")));
            crate::hosts::start(core.clone(), hosts, Default::default(), cx);
            crate::keymap::start(&core, file, cx);
            crate::remote::start(&core, cx);
            crate::prompts::start(&core, cx);
            let memory = Memory {
                windows,
                ..Memory::default()
            };
            windows::init(core.clone(), memory, cx);
            windows::show(cx);
            core
        });
        let windows = cx.windows();
        let mut app = Self { cx, core, windows };
        app.wait("the connection", State::is_connected);
        app
    }

    /// Lets the app and the server work.
    fn settle(&mut self) {
        std::thread::sleep(Duration::from_millis(5));
        self.cx.run_until_parked();
    }

    pub fn rest_for(&mut self, time: Duration) {
        let end = Instant::now() + time;
        while Instant::now() < end {
            self.settle();
        }
    }

    /// Long enough for the server to have answered everything.
    pub fn rest(&mut self) {
        for _ in 0..60 {
            self.settle();
        }
    }

    fn state(&mut self) -> State {
        self.core
            .read_with(self.cx, |core, _| State::clone(core.state()))
    }

    #[track_caller]
    fn wait(&mut self, what: &str, done: impl Fn(&State) -> bool) {
        let end = Instant::now() + PATIENCE;
        while !done(&self.state()) {
            let state = self.state();
            assert!(Instant::now() < end, "waited for {what}: {state:?}");
            self.settle();
        }
    }

    pub fn workspace<T>(
        &mut self,
        window: Place,
        run: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> T,
    ) -> T {
        let window = self.windows[window].downcast::<Shell>().unwrap();
        let done = window.update(self.cx, |shell, window, cx| {
            let workspace = shell.workspace.clone();
            workspace.update(cx, |workspace, cx| run(workspace, window, cx))
        });
        done.unwrap()
    }

    /// Runs an action as its shortcut does.
    fn run(&mut self, window: Place, action: &'static str) {
        self.press(window, action);
        self.cx.run_until_parked();
    }

    fn press(&mut self, window: Place, action: &'static str) {
        let window = self.windows[window];
        let run = |_, window: &mut Window, cx: &mut gpui::App| {
            actions::dispatch(action, window, cx);
        };
        window.update(self.cx, run).unwrap();
    }

    /// Types a key, as `enter`.
    fn key(&mut self, window: Place, key: &str) {
        let window = self.windows[window];
        for key in key.split(' ') {
            self.cx.simulate_keystrokes(window, key);
            let keystroke =
                gpui::Keystroke::parse_with_os(key, gpui::OperatingSystem::Linux).unwrap();
            // It fails when the key has closed the window.
            let _ = window.update(self.cx, move |_, window, cx| {
                let released = gpui::KeyUpEvent { keystroke };
                window.dispatch_event(gpui::PlatformInput::KeyUp(released), cx);
            });
        }
    }

    fn change_settings(&mut self, change: impl FnOnce(&mut Settings)) {
        self.cx.update(|cx| change(cx.global_mut()));
    }

    /// What the notice of the window says.
    fn notice(&mut self, window: Place) -> Option<String> {
        self.workspace(window, |workspace, _, cx| {
            let notice = workspace.notices().read(cx).front()?;
            Some(notice.title.to_string())
        })
    }

    pub fn window_count(&self) -> usize {
        self.cx.windows().len()
    }

    /// Lets the animations end.
    pub fn animate(&mut self, window: Place) {
        for _ in 0..2 {
            self.workspace(window, |_, window, _| window.refresh());
            self.cx.run_until_parked();
            self.cx.executor().advance_clock(Duration::from_millis(500));
        }
    }

    /// The question on screen.
    fn asked(&mut self, window: Place) -> Option<Closing> {
        self.workspace(window, |workspace, _, cx| {
            Some(workspace.close_card()?.read(cx).closing().clone())
        })
    }

    fn tab(&mut self, window: Place) -> Option<WindowId> {
        self.workspace(window, |workspace, _, _| workspace.tab_id().cloned())
    }

    /// Another client of the same server, which makes the sessions.
    pub fn other(server: &Server) -> Rex {
        let options = Options {
            address: server.socket().into(),
            ..Options::default()
        };
        let (rex, _) = Rex::start(options).unwrap();
        let end = Instant::now() + PATIENCE;
        while !rex.state().is_connected() {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(5));
        }
        rex
    }

    /// The tabs that the server has in a session. `None` when the session is gone.
    fn server_tabs(rex: &Rex, session: &SessionId) -> Option<Vec<WindowId>> {
        let session = serde_json::json!({ "session_id": session });
        let view = rex.call("session.view", session).wait().ok()?;
        let view: Session = serde_json::from_value(view).unwrap();
        Some(view.windows.into_iter().map(|tab| tab.id).collect())
    }
}

fn options(socket: &Path) -> Options {
    Options {
        address: socket.into(),
        ..Options::default()
    }
}

fn cat() -> BlockSpec {
    BlockSpec::command(&["cat"])
}

/// A session with this many tabs. The first one is active.
pub fn session(rex: &Rex, tabs: usize) -> (SessionId, Vec<WindowId>) {
    let session = rex.create_session(None, &cat()).wait().unwrap();
    let end = Instant::now() + PATIENCE;
    while rex.state().session(&session).is_none() {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(5));
    }
    for _ in 1..tabs {
        rex.new_window(&session, &cat(), false).unwrap();
    }
    loop {
        let found = TestApp::server_tabs(rex, &session).unwrap();
        if found.len() == tabs {
            return (session, found);
        }
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub fn showing(session: &SessionId) -> WindowMemory {
    WindowMemory {
        session: Some(session.to_string()),
        ..WindowMemory::default()
    }
}

/// The folder of a server that `rex server start` has started: it ends with the test.
struct Started(Server);

impl Started {
    fn new(options: &[&str]) -> Self {
        let started = Self(Server::prepare(&[]));
        let mut start = started.rex("start");
        assert!(start.args(options).status().unwrap().success());
        started
    }

    fn rex(&self, command: &str) -> std::process::Command {
        let mut rex = std::process::Command::new("rex");
        let address = format!("unix://{}", self.0.socket().display());
        rex.args(["--server", &address, "server", command]);
        rex.stdout(std::process::Stdio::null());
        rex
    }
}

impl Drop for Started {
    fn drop(&mut self) {
        let _ = self
            .rex("stop")
            .stderr(std::process::Stdio::null())
            .status();
    }
}

/// `rex server start` keeps notes in the folders of the user, and the app gives it its own variables.
/// So a test about it runs again in another process, whose folders are private: `true` there. In
/// the first process, all is done.
fn has_private_folders(test: &str) -> bool {
    const PRIVATE: &str = "DINOREX_TEST_PRIVATE";
    if std::env::var_os(PRIVATE).is_some() {
        return true;
    }
    let private = Server::prepare(&[]);
    // A test can put its own programs first: see `stand_in`.
    let mut path = private.folder.join("home/bin").into_os_string();
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap());
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([test, "--exact", "--ignored", "--nocapture"])
        .env_clear()
        .env(PRIVATE, "yes")
        .env("PATH", path)
        .env("LANG", "C.UTF-8")
        .env("SHELL", "/bin/sh")
        .env("HOME", private.folder.join("home"))
        .env("XDG_RUNTIME_DIR", private.folder.join("run"))
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}{errors}");
    assert!(said.contains("1 passed"), "{said}");
    false
}

/// Puts a `rex` of ours before the real one, that the text runs with `real "$@"`. Only in a test
/// with private folders.
fn stand_in(server: &Server, text: &str) {
    let folder = PathBuf::from(std::env::var_os("HOME").unwrap()).join("bin");
    std::fs::create_dir_all(&folder).unwrap();
    server.program(
        "rex",
        &format!("real() {{ PATH=${{PATH#*:}} rex \"$@\"; }}\n{text}"),
    );
    std::fs::rename(server.folder.join("rex"), folder.join("rex")).unwrap();
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_refused_move_of_the_only_tab_keeps_its_session(cx: &mut TestAppContext) {
    // The next session is full: it refuses the tab.
    let server = Server::with(&["--max-windows", "1"]);
    let rex = TestApp::other(&server);
    let from = rex.create_session(Some("from"), &cat()).wait().unwrap();
    rex.create_session(Some("to"), &cat()).wait().unwrap();
    let mut app = TestApp::open(&server.socket(), vec![showing(&from)], cx);
    app.wait("both sessions", |state| state.sessions.len() == 2);
    let tabs = TestApp::server_tabs(&rex, &from);
    app.rest();

    app.run(0, "client.tab.move_to_next_session");
    app.rest();
    assert_eq!(TestApp::server_tabs(&rex, &from), tabs);
    assert!(app.state().session(&from).is_some());
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_session_goes_away_once_its_only_tab_has_moved(cx: &mut TestAppContext) {
    let server = Server::start();
    let rex = TestApp::other(&server);
    let from = rex.create_session(Some("from"), &cat()).wait().unwrap();
    let to = rex.create_session(Some("to"), &cat()).wait().unwrap();
    let mut app = TestApp::open(&server.socket(), vec![showing(&from)], cx);
    app.wait("both sessions", |state| state.sessions.len() == 2);
    app.rest();
    let moved = app.tab(0);

    app.run(0, "client.tab.move_to_next_session");
    app.wait("the end of the empty session", |state| {
        state.session(&from).is_none()
    });
    app.rest();
    assert_eq!(TestApp::server_tabs(&rex, &from), None);
    assert_eq!(TestApp::server_tabs(&rex, &to).unwrap().len(), 2);
    assert_eq!(app.tab(0), moved);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_closed_tab_can_come_back_after_the_end_of_the_last_one(cx: &mut TestAppContext) {
    let server = Server::start();
    let rex = TestApp::other(&server);
    let session = rex.create_session(None, &cat()).wait().unwrap();
    let mut app = TestApp::open(&server.socket(), vec![showing(&session)], cx);
    app.wait("the session", |state| state.session(&session).is_some());
    app.run(0, "client.tab.new");
    app.wait("the new tab", |state| {
        let session = state.session(&session).unwrap();
        session.settled && session.windows.len() == 2
    });
    app.rest();
    let tabs = TestApp::server_tabs(&rex, &session).unwrap();

    app.run(0, "client.tab.close");
    app.rest();
    if app.workspace(0, |workspace, _, _| workspace.close_card().is_some()) {
        app.run(0, "client.tab.close");
        app.rest();
    }
    let [last] = &TestApp::server_tabs(&rex, &session).unwrap()[..] else {
        panic!("one tab must be left");
    };
    // As when its program ends.
    rex.close_window(&session, last, Duration::ZERO).unwrap();
    app.rest();
    app.run(0, "session.undo_close");
    app.rest();
    let back = TestApp::server_tabs(&rex, &session).expect("the session is gone");
    assert_eq!(back.len(), 1);
    assert!(tabs.contains(&back[0]) && back[0] != *last);
    assert_eq!(app.tab(0), Some(back[0].clone()));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn an_empty_session_goes_away_when_nothing_can_come_back(cx: &mut TestAppContext) {
    let server = Server::start();
    let rex = TestApp::other(&server);
    let session = rex.create_session(None, &cat()).wait().unwrap();
    let mut app = TestApp::open(&server.socket(), vec![showing(&session)], cx);
    app.wait("the session", |state| state.session(&session).is_some());
    app.run(0, "pane.split.right");
    app.rest();
    let pane = app.workspace(0, |workspace, _, cx| workspace.current_pane(cx));
    let closing = Closing::Panes(session.clone(), vec![pane.unwrap().1]);
    app.workspace(0, |workspace, _, cx| workspace.close(closing, cx));
    app.rest();
    let tabs = TestApp::server_tabs(&rex, &session).unwrap();
    rex.close_window(&session, &tabs[0], Duration::ZERO)
        .unwrap();
    app.rest();
    assert_eq!(TestApp::server_tabs(&rex, &session), Some(vec![]));

    app.cx.executor().advance_clock(Duration::from_secs(80));
    app.rest();
    assert_eq!(TestApp::server_tabs(&rex, &session), None);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_tab_chosen_during_a_cut_stays(cx: &mut TestAppContext) {
    let server = Server::start();
    let proxy = Proxy::start(&server);
    let rex = TestApp::other(&server);
    let (session, tabs) = session(&rex, 2);
    let mut app = TestApp::open(&proxy.socket, vec![showing(&session)], cx);
    app.rest();
    assert_eq!(app.tab(0).as_ref(), Some(&tabs[0]));

    proxy.cut();
    app.wait("the cut", |state| !state.is_connected());
    app.run(0, "client.tab.next");
    assert_eq!(app.tab(0).as_ref(), Some(&tabs[1]));
    app.wait("the connection", State::is_connected);
    app.rest();
    assert_eq!(app.tab(0).as_ref(), Some(&tabs[1]));
    let active = rex.state().session(&session).unwrap().active_window.clone();
    assert_eq!(active.as_ref(), Some(&tabs[1]));

    // While all is well, the window follows the server.
    rex.focus_window(&session, &tabs[0]).unwrap();
    app.rest();
    assert_eq!(app.tab(0).as_ref(), Some(&tabs[0]));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn only_the_last_close_offers_to_undo(cx: &mut TestAppContext) {
    let server = Server::start();
    let rex = TestApp::other(&server);
    let (session, tabs) = session(&rex, 4);
    let mut app = TestApp::open(&server.socket(), vec![showing(&session); 2], cx);
    app.rest();
    let close = |app: &mut TestApp, window, tab: &WindowId| {
        let closing = Closing::Tabs(session.clone(), vec![tab.clone()]);
        app.workspace(window, |workspace, _, cx| workspace.close(closing, cx));
        app.rest();
    };
    close(&mut app, 0, &tabs[1]);
    assert_eq!(app.notice(0).as_deref(), Some("Tab Closed"));
    close(&mut app, 1, &tabs[2]);
    assert_eq!(app.notice(0), None);
    assert_eq!(app.notice(1).as_deref(), Some("Tab Closed"));

    app.run(0, "session.undo_close");
    app.rest();
    assert_eq!(app.notice(1), None);
    let left = TestApp::server_tabs(&rex, &session).unwrap();
    assert_eq!(left, [&tabs[0], &tabs[2], &tabs[3]].map(Clone::clone));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn undo_does_not_go_past_a_refused_close(cx: &mut TestAppContext) {
    let server = Server::start();
    let rex = TestApp::other(&server);
    let (session, tabs) = session(&rex, 4);
    let mut app = TestApp::open(&server.socket(), vec![showing(&session)], cx);
    app.rest();
    let close = |app: &mut TestApp, tabs: Vec<WindowId>| {
        let closing = Closing::Tabs(session.clone(), tabs);
        app.workspace(0, |workspace, _, cx| workspace.close(closing, cx));
        app.rest();
    };
    let nowhere = WindowId::new("window:nowhere");
    close(&mut app, vec![tabs[1].clone()]);
    close(&mut app, vec![tabs[2].clone(), nowhere]);
    app.run(0, "session.undo_close");
    app.rest();
    let left = TestApp::server_tabs(&rex, &session).unwrap();
    assert_eq!(left, [&tabs[0], &tabs[2], &tabs[3]].map(Clone::clone));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn output_is_still_news_after_a_cut(cx: &mut TestAppContext) {
    let server = Server::start();
    let proxy = Proxy::start(&server);
    let rex = TestApp::other(&server);
    let (session, tabs) = session(&rex, 2);
    let mut app = TestApp::open(&proxy.socket, vec![showing(&session)], cx);
    app.rest();
    let state = rex.state();
    let hidden = state.session(&session).unwrap().window(&tabs[1]).unwrap();
    let hidden = hidden.focused_block.clone().unwrap();
    let text = Input::Text("news".into());
    rex.input(&session, &hidden, &text).unwrap();
    app.rest();

    proxy.cut();
    app.wait("the cut", |state| !state.is_connected());
    app.wait("the connection", State::is_connected);
    app.rest();
    let closing = Closing::Tabs(session, vec![tabs[1].clone()]);
    let ask = closing.clone();
    app.workspace(0, |workspace, window, cx| {
        workspace.ask_close(ask, window, cx)
    });
    app.rest();
    assert_eq!(app.asked(0), Some(closing));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn several_windows_open_one_first_session(cx: &mut TestAppContext) {
    let server = Server::start();
    let windows = vec![WindowMemory::default(); 3];
    let mut app = TestApp::open(&server.socket(), windows, cx);
    app.rest();
    let sessions = app.state().sessions;
    assert_eq!(sessions.len(), 1);
    for window in 0..3 {
        assert_eq!(app.tab(window), sessions[0].active_window);
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn another_action_cancels_the_question(cx: &mut TestAppContext) {
    let server = Server::start();
    let rex = TestApp::other(&server);
    let (session, tabs) = session(&rex, 2);
    let mut app = TestApp::open(&server.socket(), vec![showing(&session)], cx);
    app.change_settings(|settings| settings.confirm_close = ConfirmClose::Always);
    app.rest();

    app.run(0, "client.tab.close");
    let first = Closing::Tabs(session.clone(), vec![tabs[0].clone()]);
    assert_eq!(app.asked(0), Some(first));
    app.run(0, "client.tab.next");
    assert_eq!(app.asked(0), None);
    app.key(0, "enter");
    app.rest();
    assert_eq!(TestApp::server_tabs(&rex, &session).unwrap(), tabs);

    // A question about one thing does not close another one.
    app.run(0, "client.tab.close");
    app.run(0, "session.close");
    assert_eq!(app.asked(0), Some(Closing::Session(session.clone())));
    app.rest();
    assert_eq!(TestApp::server_tabs(&rex, &session).unwrap(), tabs);
    // The same shortcut again is the answer.
    app.animate(0);
    app.run(0, "session.close");
    app.rest();
    assert_eq!(TestApp::server_tabs(&rex, &session), None);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_question_takes_the_keys_only_once_it_is_visible(cx: &mut TestAppContext) {
    let server = Server::start();
    let rex = TestApp::other(&server);
    let (session, tabs) = session(&rex, 2);
    let mut app = TestApp::open(&server.socket(), vec![showing(&session)], cx);
    app.change_settings(|settings| settings.confirm_close = ConfirmClose::Always);
    app.rest();
    app.run(0, "client.tab.close");
    app.key(0, "enter");
    app.run(0, "client.tab.close");
    app.rest();
    assert_eq!(TestApp::server_tabs(&rex, &session).unwrap(), tabs);

    app.animate(0);
    app.key(0, "enter");
    app.rest();
    assert_eq!(TestApp::server_tabs(&rex, &session).unwrap(), tabs[1..]);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn another_action_stops_a_close_that_looks_for_a_reason(cx: &mut TestAppContext) {
    let server = Server::start();
    let rex = TestApp::other(&server);
    let (session, tabs) = session(&rex, 2);
    let mut app = TestApp::open(&server.socket(), vec![showing(&session)], cx);
    app.rest();
    let hidden = Closing::Tabs(session.clone(), vec![tabs[1].clone()]);
    app.workspace(0, |workspace, window, cx| {
        workspace.ask_close(hidden, window, cx)
    });
    app.run(0, "client.tab.next");
    app.rest();
    assert_eq!(app.asked(0), None);
    assert_eq!(TestApp::server_tabs(&rex, &session).unwrap(), tabs);
}
