//! The Quick Terminal and Toggle Visibility: which windows are open, and what they show.

use super::*;
use crate::hosts::HERE;
use crate::quick_terminal::{self, LABEL};
use crate::shell::Shell;
use crate::windows;
use gpui::WindowHandle;

struct Lab {
    _server: Server,
    session: SessionId,
    rex: Rex,
}

impl Lab {
    /// An app with one window, which shows a session of one tab.
    fn open(cx: &mut TestAppContext) -> (Self, TestApp<'_>) {
        let server = Server::start();
        let rex = TestApp::other(&server);
        let (session, _) = session(&rex, 1);
        let mut app = TestApp::open(&server.socket(), vec![showing(&session)], cx);
        app.rest();
        let lab = Self {
            _server: server,
            session,
            rex,
        };
        (lab, app)
    }
}

fn toggle(app: &mut TestApp) {
    app.cx.update(quick_terminal::toggle);
    app.rest();
}

fn panel(app: &mut TestApp) -> Option<WindowHandle<Shell>> {
    let open = app.cx.update(|cx| windows::quick(cx))?;
    let mut windows = app.cx.windows().into_iter();
    let window = windows.find(|window| window.window_id() == open)?;
    window.downcast::<Shell>()
}

fn quick_session(app: &mut TestApp) -> Option<Session> {
    let state = app.state();
    let mut sessions = state.sessions.iter();
    let quick = sessions.find(|session| session.label == LABEL)?;
    Some(Session::clone(quick))
}

fn normal(app: &mut TestApp) -> usize {
    app.cx.update(|cx| windows::count(cx))
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_quick_terminal_keeps_its_session_until_its_tab_closes(cx: &mut TestAppContext) {
    let (lab, mut app) = Lab::open(cx);
    toggle(&mut app);
    let session = quick_session(&mut app).expect("a session of its own");
    assert_eq!(session.windows.len(), 1);
    let shell = panel(&mut app).expect("a panel");
    assert_eq!(normal(&mut app), 1, "it is not a window like the others");

    // The other window says where the tab is.
    let tab = session.windows[0].id.clone();
    let holder = app.cx.update(|cx| windows::holder(&HERE, &tab, cx));
    assert_eq!(holder, Some(shell.window_id()));

    // It opens on the same session.
    let _ = shell.update(app.cx, |_, window, _| window.remove_window());
    app.rest();
    assert!(panel(&mut app).is_none());
    toggle(&mut app);
    assert!(panel(&mut app).is_some());
    assert_eq!(quick_session(&mut app).unwrap().id, session.id);

    // The end of its only tab is the end of both.
    let pane = tab_pane(&session);
    lab.rex
        .close_block(&session.id, &pane, Duration::ZERO)
        .unwrap();
    app.rest();
    assert!(panel(&mut app).is_none());
    assert_eq!(normal(&mut app), 1);
}

fn tab_pane(session: &Session) -> BlockId {
    let mut blocks = session.windows[0].blocks();
    blocks.next().expect("a pane").id.clone()
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_panel_stays_on_its_session(cx: &mut TestAppContext) {
    let (lab, mut app) = Lab::open(cx);
    toggle(&mut app);
    let own = quick_session(&mut app).unwrap().id;
    let shell = panel(&mut app).unwrap();
    let other = lab.session.clone();
    let _ = shell.update(app.cx, |shell, _, cx| {
        let workspace = &shell.workspace;
        workspace.update(cx, |workspace, cx| workspace.show_session(&other, cx))
    });
    app.rest();
    let shown = shell.read_with(app.cx, |shell, cx| {
        shell
            .workspace
            .read(cx)
            .session(cx)
            .map(|found| found.id.clone())
    });
    assert_eq!(shown.unwrap(), Some(own));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_app_hides_and_comes_back_with_its_windows(cx: &mut TestAppContext) {
    let (_lab, mut app) = Lab::open(cx);
    app.run(0, "client.window.new");
    app.rest();
    assert_eq!(normal(&mut app), 2);
    let front = app.cx.windows()[1];
    let _ = front.update(app.cx, |_, window, _| window.activate_window());
    app.rest();

    app.cx.update(windows::toggle_visibility);
    app.rest();
    assert_eq!(normal(&mut app), 0);
    app.cx.update(windows::toggle_visibility);
    app.rest();
    assert_eq!(normal(&mut app), 2);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_notification_of_its_session_opens_the_quick_terminal(cx: &mut TestAppContext) {
    let (lab, mut app) = Lab::open(cx);
    toggle(&mut app);
    let session = quick_session(&mut app).unwrap();
    let pane = tab_pane(&session);
    let close = |app: &mut TestApp| {
        let shell = panel(app).unwrap();
        let _ = shell.update(app.cx, |_, window, _| window.remove_window());
        app.rest();
    };
    let open = |app: &mut TestApp, session: &SessionId, pane: &BlockId| {
        let (session, pane) = (session.clone(), pane.clone());
        app.cx
            .update(|cx| crate::notify::open_pane(windows::core(cx), session, pane, None, cx));
        app.rest();
    };
    close(&mut app);
    open(&mut app, &session.id, &pane);
    let shell = panel(&mut app).expect("the panel is open");
    let front = app.cx.update(|cx| cx.active_window()).unwrap();
    assert_eq!(front.window_id(), shell.window_id());

    // The others stay in the window with tabs.
    let other = tab_pane(app.state().session(&lab.session).unwrap());
    open(&mut app, &lab.session, &other);
    let front = app.cx.update(|cx| cx.active_window()).unwrap();
    assert_eq!(front.window_id(), app.windows[0].window_id());
}
