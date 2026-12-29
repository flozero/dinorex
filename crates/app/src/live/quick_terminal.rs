//! The Quick Terminal and Toggle Visibility: which windows are open, and what they show.

use super::*;
use crate::hosts::HERE;
use crate::quick_terminal::{self, LABEL};
use crate::shell::{self, Shell};
use crate::windows;
use dinorex_ui::settings::ShownWhen;
use dinorex_ui::{Notice, NoticeKind};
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
    assert!(panel(&mut app).is_none(), "the other window is in front");
    toggle(&mut app);
    let shell = panel(&mut app).unwrap();
    let shown = shell.read_with(app.cx, |shell, cx| {
        let session = shell.workspace.read(cx).session(cx);
        session.map(|found| found.id.clone())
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
fn a_new_window_from_the_panel_is_an_ordinary_one(cx: &mut TestAppContext) {
    let (_lab, mut app) = Lab::open(cx);
    toggle(&mut app);
    let shell = panel(&mut app).unwrap();
    let _ = shell.update(app.cx, |shell, _, cx| {
        let workspace = &shell.workspace;
        workspace.update(cx, |workspace, cx| workspace.new_window(cx))
    });
    app.rest();
    assert_eq!(normal(&mut app), 2);
    assert!(panel(&mut app).is_none(), "it gives way to the new window");
    toggle(&mut app);
    assert!(panel(&mut app).is_some(), "the panel can open again");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_panel_shows_what_comes_while_the_user_is_in_it(cx: &mut TestAppContext) {
    let (lab, mut app) = Lab::open(cx);
    let tell = |app: &mut TestApp, title: &'static str| {
        let notice = Notice::new(NoticeKind::Info, title);
        app.cx.update(|cx| shell::notify(notice, cx));
        app.cx.run_until_parked();
    };
    let told = |app: &mut TestApp, shell: WindowHandle<Shell>| {
        shell.read_with(app.cx, |shell, cx| {
            let notices = shell.workspace.read(cx).notices().read(cx);
            notices.front().map(|notice| notice.title.to_string())
        })
    };
    toggle(&mut app);
    let shell = panel(&mut app).unwrap();
    tell(&mut app, "One");
    assert_eq!(told(&mut app, shell).unwrap().as_deref(), Some("One"));
    assert_eq!(app.notice(0), None);

    // What the panel shows elsewhere is in the other window, in front.
    let session = lab.session.clone();
    let _ = shell.update(app.cx, |shell, _, cx| {
        let workspace = &shell.workspace;
        workspace.update(cx, |workspace, cx| workspace.show_session(&session, cx))
    });
    app.rest();
    assert!(panel(&mut app).is_none());
    tell(&mut app, "Two");
    assert_eq!(app.notice(0).as_deref(), Some("Two"));

    // Without a window, a notice waits for one, unless it is over before.
    let first = app.windows[0];
    let _ = first.update(app.cx, |_, window, _| window.remove_window());
    app.rest();
    tell(&mut app, "Three");
    let old = Notice::new(NoticeKind::Info, "Four").about("old");
    app.cx.update(|cx| shell::notify(old, cx));
    app.cx.update(|cx| shell::dismiss("old", cx));
    toggle(&mut app);
    let shell = panel(&mut app).unwrap();
    assert_eq!(told(&mut app, shell).unwrap().as_deref(), Some("Three"));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn hidden_windows_come_back_with_a_new_one(cx: &mut TestAppContext) {
    let (lab, mut app) = Lab::open(cx);
    let front = app.windows[0];
    let _ = front.update(app.cx, |_, window, _| window.activate_window());
    app.rest();
    app.cx.update(windows::toggle_visibility);
    app.rest();
    assert_eq!(normal(&mut app), 0);
    // As from the palette of the panel.
    let session = lab.session.clone();
    app.cx
        .update(|cx| windows::open_session(&HERE, &session, cx));
    app.rest();
    assert_eq!(normal(&mut app), 2);
    app.cx.update(windows::show);
    app.rest();
    assert_eq!(normal(&mut app), 2, "none waits any more");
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

    // It comes back when it is on its way out.
    app.cx.update(quick_terminal::hide);
    app.cx.run_until_parked();
    open(&mut app, &session.id, &pane);
    app.rest_for(Duration::from_secs(1));
    assert!(panel(&mut app).is_some());

    // The others stay in the window with tabs, and the panel leaves.
    let other = tab_pane(app.state().session(&lab.session).unwrap());
    open(&mut app, &lab.session, &other);
    assert!(panel(&mut app).is_none());
    let front = app.cx.update(|cx| cx.active_window()).unwrap();
    assert_eq!(front.window_id(), app.windows[0].window_id());
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_tabs_of_the_panel_have_their_own_setting(cx: &mut TestAppContext) {
    let (_lab, mut app) = Lab::open(cx);
    toggle(&mut app);
    let session = quick_session(&mut app).unwrap();
    let shell = panel(&mut app).unwrap();
    let _ = shell.update(app.cx, |shell, window, cx| {
        let new_tab = "client.tab.new".into();
        let workspace = &shell.workspace;
        workspace.update(cx, |workspace, cx| {
            actions::perform(workspace, &new_tab, window, cx).unwrap()
        })
    });
    let is_there = |state: &State| {
        let quick = state.session(&session.id);
        quick.is_some_and(|quick| quick.windows.len() == 2)
    };
    app.wait("the second tab", is_there);
    app.rest();
    for (shown, has_tabs) in [
        (ShownWhen::Always, true),
        (ShownWhen::OnHover, true),
        (ShownWhen::Hidden, false),
    ] {
        app.change_settings(|settings| settings.quick_terminal.toolbar = shown);
        let now = shell.read_with(app.cx, |shell, cx| {
            let workspace = shell.workspace.read(cx);
            (workspace.toolbar_shown(cx), workspace.has_tabs(cx))
        });
        assert_eq!(now.unwrap(), (shown, has_tabs));
        // The other window keeps its bar.
        let other = app.workspace(0, |workspace, _, cx| workspace.toolbar_shown(cx));
        assert_eq!(other, ShownWhen::Always);
    }
}
