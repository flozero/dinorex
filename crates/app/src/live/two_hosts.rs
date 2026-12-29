//! What must not go from a host to another: keys, sessions, actions.

use super::hosts::ask;
use super::*;
use crate::drag::{Carried, Target};
use crate::hosts::{HERE, HostId, HostStatus, actions};
use crate::palette::{self, For};
use crate::quick_terminal;
use crate::request::Request;
use serde_json::json;
use std::os::unix::fs::symlink;

struct Lab {
    here: Server,
    far: Server,
    mine: SessionId,
    theirs: SessionId,
    rex_here: Rex,
    rex_far: Rex,
}

impl Lab {
    /// An app that shows a session of Studio. This computer has one too.
    fn open(cx: &mut TestAppContext) -> (Self, TestApp<'_>, HostId) {
        let (here, far) = (Server::start(), Server::start());
        let (rex_here, rex_far) = (TestApp::other(&here), TestApp::other(&far));
        let (mine, _) = session(&rex_here, 1);
        let (theirs, _) = session(&rex_far, 1);
        let mut app = TestApp::open(&here.socket(), vec![showing(&mine)], cx);
        let host = app.add_host("Studio", &far.socket());
        app.wait_host(&host, "the connection", HostStatus::is_connected);
        app.key(0, "escape");
        app.enter(&host);
        assert_eq!(app.place(), (host.clone(), Some(theirs.clone())));
        let lab = Self {
            here,
            far,
            mine,
            theirs,
            rex_here,
            rex_far,
        };
        (lab, app, host)
    }

    fn tabs(&self) -> (usize, usize) {
        let count = |rex, session| TestApp::server_tabs(rex, session).unwrap().len();
        (
            count(&self.rex_here, &self.mine),
            count(&self.rex_far, &self.theirs),
        )
    }
}

/// Makes the last window one for the tab of Studio.
fn only_that_tab(app: &mut TestApp, host: &HostId, session: &SessionId) {
    let tab = app.tab(0).unwrap();
    let (host, session) = (host.clone(), session.clone());
    app.cx
        .update(|cx| windows::open_for(&host, &session, &tab, cx));
    app.rest();
    let window = app.windows.remove(0);
    let _ = window.update(app.cx, |_, window, _| window.remove_window());
    app.rest();
    app.windows = app.cx.windows();
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_window_never_changes_host_by_itself(cx: &mut TestAppContext) {
    let (lab, mut app, host) = Lab::open(cx);
    app.change_hosts(|hosts, cx| hosts.disconnect(&host, cx));
    app.rest();
    assert_eq!(app.status(&host), HostStatus::Disconnected);
    assert_eq!(app.place().0, host, "the keys would go to another computer");
    app.change_hosts(|hosts, cx| hosts.connect(&host, cx));
    app.wait_host(&host, "the way back", HostStatus::is_connected);
    app.rest();
    assert_eq!(app.place(), (host, Some(lab.theirs.clone())));
    app.types(&lab.rex_far, &lab.theirs, "back");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_host_in_use_stays_when_another_says_the_same(cx: &mut TestAppContext) {
    let (lab, mut app, host) = Lab::open(cx);
    let address = lab.here.folder.join("attic.sock");
    let attic = app.add_host("Attic", &address);
    app.change_hosts(|hosts, cx| hosts.move_to(&attic, 0, cx));
    app.rest();
    app.key(0, "escape");
    symlink(lab.far.socket(), &address).unwrap();
    app.wait_host(&attic, "the question", |status| status.needs_user());
    app.rest();
    assert!(app.status(&host).is_connected());
    assert_eq!(app.place(), (host, Some(lab.theirs.clone())));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn trying_again_connects_a_host(cx: &mut TestAppContext) {
    let (lab, mut app, _) = Lab::open(cx);
    let other = Server::start();
    let address = lab.here.folder.join("attic.sock");
    let attic = app.add_host("Attic", &address);
    app.wait_host(&attic, "the error", HostStatus::can_retry);
    symlink(other.socket(), &address).unwrap();
    app.change_hosts(|hosts, cx| hosts.retry(&attic, cx));
    app.wait_host(&attic, "the connection", HostStatus::is_connected);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn what_is_for_this_computer_does_not_go_to_the_tab_of_another(cx: &mut TestAppContext) {
    let (lab, mut app, host) = Lab::open(cx);
    only_that_tab(&mut app, &host, &lab.theirs);
    app.cx
        .update(|cx| Request::OpenFolder("/tmp".into()).answer(cx));
    app.rest();
    assert_eq!(lab.tabs(), (2, 1), "the folder is one of this computer");
    let sessions = lab.rex_far.state().sessions.len();
    app.workspace(0, |workspace, window, cx| {
        actions::act(For::NewSession, &HERE, workspace, window, cx)
    });
    app.rest();
    assert_eq!(lab.rex_far.state().sessions.len(), sessions);
    assert_eq!(lab.rex_here.state().sessions.len(), 2);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_program_of_this_computer_does_nothing_on_another(cx: &mut TestAppContext) {
    let (lab, mut app, host) = Lab::open(cx);
    ask(&mut app, &HERE, &lab.rex_here, "client.tab.new", json!({})).unwrap_err();
    assert_eq!(lab.tabs(), (1, 1));
    // What is about the app alone needs no place.
    let url = json!({"url": "https://a.example/"});
    ask(&mut app, &HERE, &lab.rex_here, "client.url.open", url).unwrap();
    assert!(app.cx.opened_url().is_some());
    // A window that shows this computer is the one, even behind.
    app.cx.update(windows::open_one);
    app.rest();
    app.cx.update(|cx| {
        let first = cx.windows()[0].window_id();
        windows::used(first, cx);
    });
    ask(&mut app, &HERE, &lab.rex_here, "client.tab.new", json!({})).unwrap();
    assert_eq!(lab.tabs(), (2, 1));
    assert_eq!(app.place().0, host);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn an_undo_is_about_the_host_of_the_tab(cx: &mut TestAppContext) {
    let (lab, mut app, _) = Lab::open(cx);
    let more = |rex: &Rex, session| rex.new_window(session, &cat(), true).unwrap();
    more(&lab.rex_here, &lab.mine);
    more(&lab.rex_far, &lab.theirs);
    app.rest();
    assert_eq!(lab.tabs(), (2, 2));
    app.change_settings(|settings| settings.confirm_close = ConfirmClose::Never);
    app.run(0, "client.tab.close");
    app.rest();
    assert_eq!(lab.tabs(), (2, 1));
    app.enter(&HERE);
    let window = app.windows[0].downcast::<Shell>().unwrap();
    let _ = window.update(app.cx, |shell, window, cx| {
        let notices = shell.workspace.read(cx).notices().clone();
        let notice = notices.read(cx).front().cloned().unwrap();
        notice.press(window, cx);
    });
    app.rest();
    assert_eq!(lab.tabs(), (2, 2));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_drag_does_not_go_to_another_host(cx: &mut TestAppContext) {
    let (lab, mut app, host) = Lab::open(cx);
    app.cx.update(windows::open_one);
    app.rest();
    app.windows = app.cx.windows();
    let tab = app.tab(0).unwrap();
    assert_eq!(app.workspace(1, |w, _, cx| w.host(cx).clone()), HERE);
    let carried = Carried::Tabs(lab.theirs.clone(), vec![tab]);
    let load = app.workspace(0, |w, _, cx| w.load(carried, Default::default(), cx));
    assert_eq!(load.host, host);
    let to = Target::Gap(lab.mine.clone(), None);
    app.workspace(1, |w, window, cx| w.land(load, to, window, cx));
    app.rest();
    assert_eq!(lab.tabs(), (1, 1));
    assert_eq!(app.workspace(1, |w, _, cx| w.host(cx).clone()), HERE);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_activity_opens_the_panes_of_a_host(cx: &mut TestAppContext) {
    let (lab, mut app, _) = Lab::open(cx);
    let state = lab.rex_far.state();
    let pane = state.session(&lab.theirs).unwrap().windows[0]
        .blocks()
        .next()
        .unwrap()
        .id
        .clone();
    let done = json!({"data": "\x1b]7501;state=done:msg=T0s=\x1b\\\n"});
    let written = lab.rex_far.call_block(&lab.theirs, &pane, "write", done);
    written.wait().unwrap();
    app.rest();
    let items = app.workspace(0, |w, _, cx| palette::activity_items(w, cx));
    assert!(!items.is_empty());
    let opens = app.workspace(0, |_, _, cx| palette::can_go(&items[0], cx));
    assert!(opens, "{items:?}");
}

/// The host of the Quick Terminal, when it is open.
fn quick_host(app: &mut TestApp) -> Option<HostId> {
    app.cx.update(quick_terminal::toggle);
    app.rest();
    let id = app.cx.update(|cx| windows::quick(cx))?;
    let mut all = app.cx.windows().into_iter();
    let window = all.find(|window| window.window_id() == id)?;
    let shell = window.downcast::<Shell>()?;
    Some(
        shell
            .read_with(app.cx, |shell, cx| {
                shell.workspace.read(cx).host(cx).clone()
            })
            .unwrap(),
    )
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_quick_terminal_never_takes_another_host(cx: &mut TestAppContext) {
    let (lab, mut app, host) = Lab::open(cx);
    app.change_settings(|settings| settings.quick_terminal_host = "Studio".into());
    app.change_hosts(|hosts, cx| hosts.disconnect(&host, cx));
    app.rest();
    assert_eq!(quick_host(&mut app), Some(host.clone()));
    assert_eq!(
        lab.rex_here.state().sessions.len(),
        1,
        "a shell opened here"
    );
    // It is the same panel once the user connects the host.
    app.change_hosts(|hosts, cx| hosts.connect(&host, cx));
    app.wait_host(&host, "the way back", HostStatus::is_connected);
    app.rest();
    assert_eq!(lab.rex_far.state().sessions.len(), 2);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_quick_terminal_says_that_its_host_has_no_such_name(cx: &mut TestAppContext) {
    let (lab, mut app, _) = Lab::open(cx);
    app.change_settings(|settings| settings.quick_terminal_host = "Attic".into());
    assert_eq!(quick_host(&mut app), None);
    assert_eq!(app.notice(0).unwrap(), "The Quick Terminal Has No Host");
    assert_eq!(lab.rex_here.state().sessions.len(), 1);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_sign_in_of_a_host_opens_a_port_for_a_moment(cx: &mut TestAppContext) {
    let (lab, mut app, host) = Lab::open(cx);
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    let link = "https://login.example/";
    let count = |app: &mut TestApp| {
        app.cx
            .update(|cx| crate::tunnels::shared(cx).read(cx).open().len())
    };
    let sign_in = |app: &mut TestApp| {
        let args = json!({"url": link, "forward": {"host": "localhost", "port": port}});
        ask(app, &host, &lab.rex_far, "client.url.open", args).unwrap();
        assert_eq!(count(app), 0, "the user decides");
        let window = app.windows[0].downcast::<Shell>().unwrap();
        let _ = window.update(app.cx, |shell, window, cx| {
            let notices = shell.workspace.read(cx).notices().clone();
            let notice = notices.read(cx).front().cloned().unwrap();
            let detail = notice.detail.clone().unwrap();
            assert!(detail.contains(&format!("port {port} ")), "{detail}");
            notice.press(window, cx);
        });
        app.rest();
        assert_eq!(app.cx.opened_url().as_deref(), Some(link));
        assert_eq!(count(app), 1);
    };
    let pass = |app: &mut TestApp, seconds: u64| {
        let clock = app.cx.executor();
        clock.advance_clock(Duration::from_secs(seconds));
        app.rest();
    };

    // The browser comes back.
    sign_in(&mut app);
    pass(&mut app, 60);
    assert_eq!(count(&mut app), 1);
    drop(std::net::TcpStream::connect(("127.0.0.1", port)).unwrap());
    app.rest();
    pass(&mut app, 31);
    assert_eq!(count(&mut app), 0);
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err());

    // It never does.
    sign_in(&mut app);
    pass(&mut app, 601);
    assert_eq!(count(&mut app), 0);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_sidebar_can_leave_out_the_other_hosts(cx: &mut TestAppContext) {
    let (_lab, mut app, host) = Lab::open(cx);
    let names = |app: &mut TestApp| {
        let shell = app.windows[0].downcast::<Shell>().unwrap();
        let names = |shell: &Shell, cx: &gpui::App| shell.sidebar().read(cx).host_names(cx);
        shell.read_with(app.cx, names).unwrap()
    };
    assert_eq!(names(&mut app), ["This Computer", "Studio"]);
    app.run(0, "dinorex.sidebar.one_host.toggle");
    assert_eq!(names(&mut app), ["Studio"]);
    // It follows the window, and does not touch the host that it leaves out.
    app.enter(&HERE);
    assert_eq!(names(&mut app), ["This Computer"]);
    assert!(app.status(&host).is_connected());
    app.run(0, "dinorex.sidebar.one_host.toggle");
    assert_eq!(names(&mut app), ["This Computer", "Studio"]);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_host_is_tried_at_once_when_the_network_is_back(cx: &mut TestAppContext) {
    let here = Server::start();
    session(&TestApp::other(&here), 1);
    let mut far = Server::start();
    let mut app = TestApp::open(&here.socket(), vec![WindowMemory::default()], cx);
    let host = app.add_host("Studio", &far.socket());
    app.wait_host(&host, "the connection", HostStatus::is_connected);
    far.stop();
    // Long enough for the longest wait between two attempts.
    app.rest_for(Duration::from_secs(9));
    let attempt = |app: &mut TestApp| {
        let core = app.cx.update(|cx| {
            let host = crate::hosts::get(&host, cx).unwrap();
            host.core.clone().unwrap()
        });
        core.read_with(app.cx, |core, _| match core.state().connection {
            rex_client::ConnectionState::Reconnecting { attempt, .. } => attempt,
            _ => 0,
        })
    };
    let before = attempt(&mut app);
    // One has just begun its longest wait.
    while attempt(&mut app) == before {
        app.settle();
    }
    let before = attempt(&mut app);
    app.change_hosts(|hosts, cx| hosts.try_again(cx));
    app.rest_for(Duration::from_millis(500));
    assert_eq!(attempt(&mut app), before + 1);
}
