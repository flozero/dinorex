//! The whole app in windows that nobody sees, with a Rex server of its own for each test.
//!
//! `cargo test -p dinorex -- --ignored`

#[path = "../../rex-client/tests/live/server.rs"]
#[allow(dead_code)]
mod server;

use crate::actions::{self, Run};
use crate::core::Core;
use crate::shell::Shell;
use crate::windows::{self, Memory, WindowMemory};
use crate::workspace::{Closing, Workspace};
use dinorex_ui::{AnimationStyle, Settings};
use gpui::{AnyWindowHandle, Context, Entity, TestAppContext, Window};
use rex_client::*;
use server::Server;
use std::path::Path;
use std::time::{Duration, Instant};

const PATIENCE: Duration = Duration::from_secs(10);

/// One of the windows, by the order they were opened in.
type Place = usize;

struct TestApp<'a> {
    cx: &'a mut TestAppContext,
    core: Entity<Core>,
    windows: Vec<AnyWindowHandle>,
}

impl<'a> TestApp<'a> {
    /// Opens one window for each of these.
    fn open(socket: &Path, windows: Vec<WindowMemory>, cx: &'a mut TestAppContext) -> Self {
        // The client and the terminals have threads of their own.
        cx.executor().allow_parking();
        let options = Options {
            socket: socket.to_owned(),
            ..Options::default()
        };
        let core = cx.update(|cx| {
            let settings = Settings {
                animation: AnimationStyle::Off,
                ..Settings::default()
            };
            dinorex_ui::init(settings, cx);
            dinorex_term_view::init(cx);
            actions::bind_keys(cx);
            let core = Core::start(options, cx).unwrap();
            let memory = Memory {
                windows,
                ..Memory::default()
            };
            windows::restore(core.clone(), memory, cx);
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

    /// Long enough for the server to have answered everything.
    fn rest(&mut self) {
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

    fn workspace<T>(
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
            window.dispatch_action(Box::new(Run(action)), cx);
        };
        window.update(self.cx, run).unwrap();
        self.release(window);
    }

    /// Some actions run once for each press of the key.
    fn release(&mut self, window: AnyWindowHandle) {
        let window = window.downcast::<Shell>().unwrap();
        let release = |shell: &mut Shell, _: &mut Window, cx: &mut Context<Shell>| {
            shell
                .workspace
                .update(cx, |workspace, _| workspace.release_key())
        };
        // The action may have closed the window.
        let _ = window.update(self.cx, release);
    }

    fn tab(&mut self, window: Place) -> Option<WindowId> {
        self.workspace(window, |workspace, _, _| workspace.tab_id().cloned())
    }

    /// Another client of the same server, which makes the sessions.
    fn other(server: &Server) -> Rex {
        let options = Options {
            socket: server.socket(),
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

fn cat() -> BlockSpec {
    BlockSpec::command(&["cat"])
}

fn showing(session: &SessionId) -> WindowMemory {
    WindowMemory {
        session: Some(session.to_string()),
        ..WindowMemory::default()
    }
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

    app.run(0, "tab.to_next_session");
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

    app.run(0, "tab.to_next_session");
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
    app.run(0, "tab.new");
    app.wait("the new tab", |state| {
        let session = state.session(&session).unwrap();
        session.settled && session.windows.len() == 2
    });
    app.rest();
    let tabs = TestApp::server_tabs(&rex, &session).unwrap();

    app.run(0, "tab.close");
    app.rest();
    if app.workspace(0, |workspace, _, _| workspace.close_card().is_some()) {
        app.run(0, "tab.close");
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
