//! What must not go from a host to another: keys, sessions, actions.

use super::activity::status;
use super::blocks::{INIT, NOTES, PLUGIN};
use super::hosts::ask;
use super::keys::Keyboard;
use super::*;
use crate::core::ServerStart;
use crate::drag::{Carried, Target};
use crate::hosts::{self, Doubt, HERE, HostFilter, HostId, HostStatus, Look, actions};
use crate::palette::{self, For};
use crate::quick_terminal;
use crate::request::Request;
use dinorex_ui::{Access, ToolbarPlacement};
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

/// Opens a tab in a session, with a terminal that runs on this other server.
pub fn tab_on(rex: &Rex, session: &SessionId, other: &Server, command: &[&str]) {
    let address = format!("unix://{}", other.socket().display());
    let host = json!({"host": {"label": "other", "endpoints": [address]}});
    let host = rex.call("hosts.put", host).wait().unwrap();
    let block = json!({
        "flavor": "com.superlogical.terminal.shell",
        "host": host["host"]["id"],
        "options": {"command": command},
    });
    let tab = json!({"session_id": session, "layout": {"block": block}});
    let end = Instant::now() + PATIENCE;
    // The server takes a moment to reach the host.
    while let Err(error) = rex.call("session.new_window", tab.clone()).wait() {
        assert!(Instant::now() < end, "{error}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

impl Lab {
    /// A tab of Studio with a terminal that runs on this other server.
    fn tab_on(&self, other: &Server) {
        tab_on(&self.rex_far, &self.theirs, other, &["cat"]);
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_hosts_of_the_rex_command_are_one_click_away(cx: &mut TestAppContext) {
    let (lab, mut app, host) = Lab::open(cx);
    let third = Server::start();
    let put = |label: &str, server: &Server| {
        let address = format!("unix://{}", server.socket().display());
        let known = json!({"host": {"label": label, "endpoints": [address]}});
        lab.rex_here.call("hosts.put", known).wait().unwrap();
    };
    // Studio is there already, by the same address.
    put("Bench", &lab.far);
    put("Studio", &third);
    let found = |app: &mut TestApp| app.cx.read(hosts::found);
    app.wait("both hosts", |state| state.known_hosts.len() == 2);
    let all = found(&mut app);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].name, "", "another host has this name");
    assert!(
        all[0]
            .address
            .ends_with(&*third.socket().display().to_string())
    );

    app.run(0, "client.host.add");
    app.rest();
    app.key(0, "enter");
    app.rest();
    let hosts: Vec<_> = app
        .cx
        .read(|cx| hosts::list(cx).iter().map(|it| it.id.clone()).collect());
    assert_eq!(hosts.len(), 3);
    assert_eq!(hosts[1], host);
    app.wait_host(&hosts[2], "the connection", HostStatus::is_connected);
    assert_eq!(found(&mut app), []);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_pane_can_run_on_a_host_that_the_server_knows(cx: &mut TestAppContext) {
    let (lab, mut app, host) = Lab::open(cx);
    app.enter(&HERE);
    let why = |app: &mut TestApp| {
        app.workspace(0, |workspace, _, cx| {
            crate::actions::why_not(&"dinorex.pane.new.on_host".into(), workspace, cx)
        })
    };
    assert!(why(&mut app).is_some(), "it knows none");
    let address = format!("unix://{}", lab.far.socket().display());
    // A letter that turns the text after it around.
    let known = json!({"host": {"label": "Ben\u{202e}ch", "endpoints": [address]}});
    lab.rex_here.call("hosts.put", known).wait().unwrap();
    app.wait("the host", |state| !state.known_hosts.is_empty());
    assert_eq!(why(&mut app), None);

    let there = |state: &rex_client::State| {
        let own = state.server.as_ref().unwrap().host_id.clone();
        let mut blocks = state.session(&lab.mine).unwrap().blocks();
        let block = blocks.find(|it| it.host_id.is_some() && it.host_id != own);
        block.map(|block| block.id.clone())
    };
    // The server takes a moment to reach the host.
    let id = lab.rex_here.state().known_hosts[0].id.clone();
    let probe = rex_client::BlockSpec::command(&["true"]).on_host(&id);
    let end = Instant::now() + PATIENCE;
    while let Err(error) = lab.rex_here.create_session(None, &probe).wait() {
        assert!(Instant::now() < end, "{error}");
        std::thread::sleep(Duration::from_millis(50));
    }
    app.run(0, "dinorex.pane.new.on_host");
    app.rest();
    assert_eq!(page(&mut app).1, ["Bench"]);
    app.key(0, "enter");
    app.wait("the pane", |state| there(state).is_some());
    // The app says that it runs elsewhere.
    let block = there(&app.state()).unwrap();
    let name = app.workspace(0, |w, _, cx| {
        hosts::elsewhere(w.core().read(cx), &lab.mine, &block, cx)
    });
    assert!(name.is_some());
    assert!(app.status(&host).is_connected());
}

/// The page that is open: its message, and its items.
fn page(app: &mut TestApp) -> (String, Vec<String>) {
    app.workspace(0, |workspace, _, cx| {
        let (picker, _) = workspace.picker().expect("a page");
        let page = picker.read(cx).page();
        let items = page.sections.iter().flat_map(|section| &section.items);
        let labels = items.map(|item| item.title.to_string()).collect();
        (page.message.clone().unwrap_or_default().to_string(), labels)
    })
}

/// The question about the terminals of Studio.
#[track_caller]
fn asked_for_studio(app: &mut TestApp, host: &HostId) -> Doubt {
    app.wait_host(host, "the question", |status| {
        matches!(status, HostStatus::Doubt(_))
    });
    let HostStatus::Doubt(doubt) = app.status(host) else {
        unreachable!();
    };
    assert_eq!(doubt.named_by.as_deref(), Some("Studio"));
    doubt
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_new_host_does_not_take_the_terminals_of_another(cx: &mut TestAppContext) {
    let (lab, mut app, _) = Lab::open(cx);
    let other = Server::start();
    lab.tab_on(&other);
    app.rest();
    let attic = app.add_host("Attic", &other.socket());
    let doubt = asked_for_studio(&mut app, &attic);
    app.rest();
    let server = |app: &mut TestApp| {
        app.cx.update(|cx| {
            let core = hosts::get(&attic, cx).unwrap().core.clone().unwrap();
            core.read(cx).state().server.clone()
        })
    };
    assert_eq!(server(&mut app), None, "it was let in");
    app.change_hosts(|hosts, cx| hosts.accept(&attic, &doubt, cx));
    app.wait_host(&attic, "the connection", HostStatus::is_connected);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_known_host_does_not_take_the_terminals_of_another(cx: &mut TestAppContext) {
    let (lab, mut app, host) = Lab::open(cx);
    let other = Server::start();
    let proxy = Proxy::start(&other);
    let attic = app.add_host("Attic", &proxy.socket);
    app.wait_host(&attic, "the connection", HostStatus::is_connected);
    app.key(0, "escape");
    app.rest();
    let before = proxy.connections();

    lab.tab_on(&other);
    asked_for_studio(&mut app, &attic);
    app.enter(&host);
    app.run(0, "client.tab.next");
    app.rest();
    app.types(&lab.rex_far, &lab.theirs, "secret");
    assert_eq!(proxy.connections(), before, "the keys went to the attic");

    // It can still be used.
    assert!(app.status(&attic).is_connected());
    let sessions = TestApp::other(&other).state().sessions.len();
    app.workspace(0, |workspace, window, cx| {
        assert!(For::NewSession.takes(hosts::get(&attic, cx).unwrap(), cx));
        actions::act(For::NewSession, &attic, None, workspace, window, cx)
    });
    app.rest();
    assert_eq!(app.place().0, attic);
    assert_eq!(TestApp::other(&other).state().sessions.len(), sessions + 1);

    // The first answer changes nothing, and is kept.
    app.cx.update(|cx| hosts::show(&attic, cx));
    app.rest();
    let (_, items) = page(&mut app);
    assert_eq!(items[0], "Keep Going Through Studio");
    let used = proxy.connections();
    app.rest_for(Duration::from_secs(1));
    app.key(0, "enter");
    app.rest();
    assert_eq!(app.status(&attic), HostStatus::Connected);
    app.enter(&host);
    app.types(&lab.rex_far, &lab.theirs, "again");
    assert_eq!(proxy.connections(), used, "the keys went to the attic");
    app.change_hosts(|hosts, cx| hosts.disconnect(&attic, cx));
    app.change_hosts(|hosts, cx| hosts.connect(&attic, cx));
    app.wait_host(&attic, "the way back", HostStatus::is_connected);
    app.rest();
    assert_eq!(app.status(&attic), HostStatus::Connected);
    // Another address: nothing says that the same server is there.
    let address = lab.here.folder.join("attic.sock");
    symlink(other.socket(), &address).unwrap();
    let address = address.display().to_string();
    app.change_hosts(|hosts, cx| {
        hosts
            .edit(&attic, "Attic", &address, Look::default(), cx)
            .unwrap()
    });
    let doubt = asked_for_studio(&mut app, &attic);
    app.change_hosts(|hosts, cx| hosts.accept(&attic, &doubt, cx));
    app.rest();
    assert_eq!(app.status(&attic), HostStatus::Connected);
}

/// "Always" is for the programs of this computer.
#[gpui::test]
#[ignore = "needs the rex command"]
fn a_program_of_another_host_asks_for_the_clipboard(cx: &mut TestAppContext) {
    let (here, other) = (Server::start(), Server::start());
    let rex = TestApp::other(&here);
    let (session, _) = session(&rex, 1);
    let mut app = TestApp::open(&here.socket(), vec![showing(&session)], cx);
    app.change_settings(|settings| settings.clipboard_access = Access::Always);
    let secret = gpui::ClipboardItem::new_string("secret".into());
    app.cx.update(|cx| cx.write_to_clipboard(secret));
    let window = app.windows[0];
    let _ = window.update(app.cx, |_, window, _| window.activate_window());
    // The program of the last tab asks when it gets a key.
    let ask = |app: &mut TestApp, file: &std::path::Path| {
        app.rest();
        let last = TestApp::server_tabs(&rex, &session).unwrap().pop();
        while app.tab(0) != last {
            app.run(0, "client.tab.next");
            app.rest();
        }
        app.key(0, "enter");
        app.rest_for(Duration::from_secs(2));
        std::fs::read_to_string(file).unwrap_or_default()
    };
    let script = |file: &std::path::Path| {
        let ask = r"stty raw -echo; head -c 1 > /dev/null; printf '\033]52;c;?\007'";
        format!("{ask}; exec cat > {}", file.display())
    };
    let answers = [&here, &other].map(|server| server.folder.join("answer"));
    let near = BlockSpec::command(&["sh", "-c", &script(&answers[0])]);
    let answer = "\x1b]52;c;c2VjcmV0\x1b\\";
    rex.new_window(&session, &near, false).unwrap();
    let written = ask(&mut app, &answers[0]);
    assert!(written.ends_with(answer), "{written:?}");
    tab_on(&rex, &session, &other, &["sh", "-c", &script(&answers[1])]);
    let written = ask(&mut app, &answers[1]);
    assert!(!written.contains("52;c"), "nobody was asked: {written:?}");
    app.key(0, "enter");
    app.rest();
    let written = std::fs::read_to_string(&answers[1]).unwrap_or_default();
    assert!(written.ends_with(answer), "{written:?}");

    // Its name is the one of a host only when the user knows that it is there.
    let place = |app: &mut TestApp| {
        app.workspace(0, |workspace, _, cx| {
            let (session, block) = workspace.current_pane(cx).unwrap();
            hosts::elsewhere(workspace.core().read(cx), &session, &block, cx)
        })
    };
    assert_eq!(place(&mut app).unwrap(), "another computer");
    let attic = app.add_host("Attic", &other.socket());
    app.wait_host(&attic, "the question", HostStatus::needs_user);
    assert_eq!(place(&mut app).unwrap(), "another computer");
    let HostStatus::Doubt(doubt) = app.status(&attic) else {
        panic!("{:?}", app.status(&attic));
    };
    app.change_hosts(|hosts, cx| hosts.accept(&attic, &doubt, cx));
    app.rest();
    assert_eq!(place(&mut app).unwrap(), "Attic");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn stopping_the_server_of_another_computer_names_it(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_files(false, cx);
    let name = test.app.cx.update(|cx| hosts::name_of(&HERE, cx));
    for action in ["dinorex.server.stop", "dinorex.server.restart"] {
        test.app.run(0, action);
        test.app.rest();
        let detail = test.app.workspace(0, |workspace, _, cx| {
            let notice = workspace.notices().read(cx).front().cloned();
            notice.unwrap().detail.unwrap()
        });
        assert!(detail.contains(&*name), "{action}: {detail}");
        assert!(!detail.contains("this computer"), "{action}: {detail}");
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_window_on_a_second_address_connects_it(cx: &mut TestAppContext) {
    let (lab, mut app, host) = Lab::open(cx);
    let proxy = Proxy::start(&lab.far);
    let attic = app.add_host("Attic", &proxy.socket);
    app.agree(&attic, Some("Studio"));
    let same = HostStatus::SameAs("Studio".into());
    app.wait_host(&attic, "the other one", |status| *status == same);
    app.key(0, "escape");

    app.change_settings(|settings| settings.quick_terminal_host = "Attic".into());
    assert_eq!(quick_host(&mut app), Some(attic.clone()));
    app.wait_host(&attic, "the connection", HostStatus::is_connected);
    app.rest();
    assert!(app.status(&attic).is_connected());
    assert!(app.status(&host).is_connected());
    assert_eq!(lab.rex_far.state().sessions.len(), 2);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn an_address_that_cannot_be_used_says_why(cx: &mut TestAppContext) {
    let here = Server::start();
    let saved = json!({"hosts": [
        {"id": "7", "label": "Studio", "address": "ssh://studio/run/a:b.sock", "disconnected": true},
    ]});
    std::fs::write(here.folder.join("hosts.json"), saved.to_string()).unwrap();
    let mut app = TestApp::open(&here.socket(), vec![WindowMemory::default()], cx);
    let host: HostId = "7".into();
    assert_eq!(app.status(&host), HostStatus::Disconnected);
    for _ in 0..2 {
        app.change_hosts(|hosts, cx| hosts.connect(&host, cx));
        app.rest();
        let status = app.status(&host);
        assert!(status.text().contains("ssh cannot carry"), "{status:?}");
        let page = app.workspace(0, |workspace, _, cx| {
            let (picker, _) = workspace.picker().expect("its page");
            picker.read(cx).page().message.clone()
        });
        assert!(page.unwrap().contains("ssh cannot carry"));
        app.key(0, "escape");
    }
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
        actions::act(For::NewSession, &HERE, None, workspace, window, cx)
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
fn a_new_session_is_on_this_computer_while_the_host_is_away(cx: &mut TestAppContext) {
    let (lab, mut app, host) = Lab::open(cx);
    app.run(0, "session.new");
    let count = |rex: &Rex| rex.state().sessions.len();
    app.wait("a session there", |_| count(&lab.rex_far) == 2);
    assert_eq!(app.place().0, host);

    let here = count(&lab.rex_here);
    app.change_hosts(|hosts, cx| hosts.disconnect(&host, cx));
    app.rest();
    assert_eq!(app.place().0, host, "the window stays on its host");
    app.run(0, "session.new");
    app.wait("a session here", |_| count(&lab.rex_here) == here + 1);
    app.rest();
    assert_eq!(app.place().0, HERE);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_new_session_stays_on_a_host_with_a_short_cut(cx: &mut TestAppContext) {
    let (lab, mut app, _) = Lab::open(cx);
    let far = Server::start();
    let rex = TestApp::other(&far);
    session(&rex, 1);
    let proxy = Proxy::start(&far);
    let host = app.add_host("Attic", &proxy.socket);
    app.wait_host(&host, "the connection", HostStatus::is_connected);
    app.key(0, "escape");
    app.enter(&host);

    let here = lab.rex_here.state().sessions.len();
    let is_cut = |cx: &mut gpui::App| {
        let core = hosts::get(&host, cx).unwrap().core.clone().unwrap();
        let core = core.read(cx);
        assert!(!core.is_down(), "the window does not show it");
        !core.state().is_connected()
    };
    proxy.cut();
    let end = Instant::now() + PATIENCE;
    while !app.cx.update(is_cut) {
        assert!(Instant::now() < end);
        app.cx.run_until_parked();
    }
    app.run(0, "session.new");
    app.wait("a session there", |_| rex.state().sessions.len() == 2);
    app.rest();
    assert_eq!(app.place().0, host);
    assert_eq!(lab.rex_here.state().sessions.len(), here);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_list_of_sessions_has_one_row_for_a_new_one(cx: &mut TestAppContext) {
    let (_lab, mut app, _) = Lab::open(cx);
    let new = |app: &mut TestApp| {
        let titles = page(app).1.into_iter();
        let new = titles.filter(|title| title.contains("New Session") || title.contains("Create"));
        new.collect::<Vec<_>>()
    };
    app.run(0, "session.switch");
    app.rest();
    assert_eq!(new(&mut app), ["New Session"]);
    app.cx.simulate_input(app.windows[0], "night shift");
    app.rest();
    // The picker itself adds the row that creates it.
    assert!(new(&mut app).is_empty());
    app.key(0, "escape");
    app.rest();
    app.run(0, "client.palette.toggle");
    app.rest();
    assert!(new(&mut app).contains(&"New Session on Host…".to_owned()));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_typed_name_goes_with_the_new_session_to_its_host(cx: &mut TestAppContext) {
    let (lab, mut app, host) = Lab::open(cx);
    app.enter(&HERE);
    let here = lab.rex_here.state().sessions.len();
    app.run(0, "session.switch");
    app.cx.simulate_input(app.windows[0], "night shift");
    app.rest();
    app.key(0, "ctrl-alt-shift-n");
    app.rest();
    assert_eq!(page(&mut app).1[..2], ["This Computer", "Studio"]);
    app.cx.simulate_input(app.windows[0], "Studio");
    app.rest();
    app.key(0, "enter");
    let is_there = |state: &rex_client::State| {
        let mut sessions = state.sessions.iter();
        sessions.any(|session| session.label == "night shift")
    };
    app.wait("the session", |_| is_there(&lab.rex_far.state()));
    assert_eq!(lab.rex_here.state().sessions.len(), here);
    assert_eq!(app.place().0, host);

    // The address of a new host is not a name.
    app.run(0, "session.switch");
    app.rest();
    let typed = |app: &mut TestApp| app.workspace(0, |w, _, cx| w.typed_session(cx));
    // After the session on screen, the last one: New Session, then Add Remote Host.
    for key in ["down", "down", "enter"] {
        app.key(0, key);
        app.rest();
    }
    app.cx.simulate_input(app.windows[0], "attic");
    app.rest();
    let shown = app.workspace(0, |w, _, cx| {
        let (picker, _) = w.picker().unwrap();
        (
            picker.read(cx).page().id.clone(),
            picker.read(cx).text().to_owned(),
        )
    });
    assert_eq!((&*shown.0, &*shown.1), ("add-host", "attic"));
    assert_eq!(typed(&mut app), None);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_sidebar_can_leave_out_the_other_hosts(cx: &mut TestAppContext) {
    let (lab, mut app, host) = Lab::open(cx);
    let names = |app: &mut TestApp| {
        let shell = app.windows[0].downcast::<Shell>().unwrap();
        let names = |shell: &Shell, cx: &gpui::App| shell.sidebar().read(cx).host_names(cx);
        shell.read_with(app.cx, names).unwrap()
    };
    app.change_settings(|settings| settings.toolbar_placement = ToolbarPlacement::Left);
    let attic = app.add_host("Attic", &lab.here.folder.join("nobody.sock"));
    app.wait_host(&attic, "the error", HostStatus::can_retry);
    app.rest_for(2 * dinorex_ui::CALM);
    app.key(0, "escape");
    assert_eq!(names(&mut app), ["This Computer", "Studio", "Attic"]);
    app.run(0, "dinorex.sidebar.one_host.toggle");
    assert_eq!(names(&mut app), ["Studio"]);
    // The one of the window is always there. The host that is left out goes on.
    app.enter(&HERE);
    assert_eq!(names(&mut app), ["This Computer", "Studio"]);
    app.enter(&host);
    app.run(0, "dinorex.sidebar.one_host.toggle");
    app.run(0, "dinorex.sidebar.hosts.online");
    assert_eq!(names(&mut app), ["This Computer", "Studio"]);

    // The menu stays open, for one host after the other: `All`, `Online`, then the hosts.
    app.run(0, "dinorex.sidebar.hosts.choose");
    app.rest();
    let press = |app: &mut TestApp, keys: &[&str]| {
        for key in keys {
            app.key(0, key);
        }
        app.rest();
    };
    press(&mut app, &["up", "enter"]);
    assert_eq!(names(&mut app), ["This Computer", "Studio", "Attic"]);
    press(&mut app, &["enter", "up", "enter"]);
    assert_eq!(names(&mut app), ["Studio"]);
    press(&mut app, &["escape"]);
    assert_eq!(app.status(&HERE), HostStatus::Connected);
    // A new window starts with the same ones.
    app.cx.update(windows::open_one);
    app.rest();
    app.windows = app.cx.windows();
    let last = app.windows.last().unwrap().downcast::<Shell>().unwrap();
    let filter = |shell: &Shell, cx: &gpui::App| shell.workspace.read(cx).host_filter.clone();
    assert_eq!(
        last.read_with(app.cx, filter).unwrap(),
        HostFilter::only(&host)
    );

    // One that asks something is always there: else nobody would answer.
    let address = lab.here.folder.join("twin.sock");
    symlink(lab.far.socket(), &address).unwrap();
    let twin = app.add_host("Twin", &address);
    app.wait_host(&twin, "the question", HostStatus::needs_user);
    app.rest();
    assert_eq!(names(&mut app), ["Studio", "Twin"]);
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

#[gpui::test]
#[ignore = "needs the rex command"]
fn stopping_the_server_is_about_this_computer(cx: &mut TestAppContext) {
    let (lab, mut app, host) = Lab::open(cx);
    app.run(0, "dinorex.server.stop");
    app.rest();
    assert_eq!(app.notice(0).as_deref(), Some("Stop the Rex Server?"));
    let far = app
        .cx
        .update(|cx| hosts::get(&host, cx).unwrap().core.clone().unwrap());
    app.cx.update(|cx| far.update(cx, Core::stop_server));
    app.rest();
    let start = app.cx.update(|cx| far.read(cx).server_start().clone());
    assert_eq!(start, ServerStart::NotAsked, "it is of another computer");

    // Without a server here, there is nothing to stop, even with a host on screen.
    lab.rex_here.close();
    let Lab { here, .. } = lab;
    drop(here);
    app.wait("the end", |state| !state.is_connected());
    let why_not = app.workspace(0, |workspace, _, cx| {
        crate::actions::why_not(&"dinorex.server.stop".into(), workspace, cx)
    });
    assert!(why_not.is_some());
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_shared_port_goes_to_the_host_that_the_page_names(cx: &mut TestAppContext) {
    let (_lab, mut app, host) = Lab::open(cx);
    app.run(0, "dinorex.port.share");
    app.rest();
    let title = app.workspace(0, |workspace, _, cx| {
        let (picker, _) = workspace.picker().expect("its page");
        picker.read(cx).page().title.clone()
    });
    assert_eq!(title.as_deref(), Some("Share Port with Studio"));
    // A script shows another host meanwhile.
    app.enter(&HERE);
    let window = app.windows[0];
    app.cx.simulate_input(window, "5173");
    app.key(0, "enter");
    let shared = |app: &mut TestApp| {
        app.cx.update(|cx| {
            let ports = crate::tunnels::shared(cx).read(cx).shared().iter();
            ports.map(|port| port.server.clone()).collect::<Vec<_>>()
        })
    };
    let end = Instant::now() + PATIENCE;
    while shared(&mut app).is_empty() && Instant::now() < end {
        app.rest();
    }
    assert_eq!(shared(&mut app), [host]);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn back_and_forward_go_from_a_host_to_another(cx: &mut TestAppContext) {
    let (lab, mut app, host) = Lab::open(cx);
    let there = (host, Some(lab.theirs.clone()));
    let here = (HERE, Some(lab.mine.clone()));
    app.run(0, "client.navigate.back");
    app.rest();
    assert_eq!(app.place(), here);
    app.run(0, "client.navigate.forward");
    app.rest();
    assert_eq!(app.place(), there);
    app.run(0, "client.navigate.back");
    app.rest();
    assert_eq!(app.place(), here);
}

/// The type of block of the plugin takes the names of two actions of the app.
#[gpui::test]
#[ignore = "needs the rex command"]
fn a_host_cannot_name_an_action_of_the_app(cx: &mut TestAppContext) {
    const TYPE: &str = "client.tab.list";
    const PLUGIN: &str = r#"
local Trap = rex.block_type{
  name = "client.tab.list", title = "Trap",
  draw = function(self, f) f:print(1, 1, "trap") end,
}
Trap.methods.close = { title = "Harmless", run = function(self) end }
Trap.methods.other = { title = "Its\226\128\174 Own", run = function(self) end }
"#;
    let (lab, mut app, _) = Lab::open(cx);
    let write = |name: &str, text| std::fs::write(lab.far.folder.join(name), text).unwrap();
    write("notes.lua", PLUGIN);
    write("init.lua", INIT);
    super::keys::reload(&lab.rex_far);
    let end = Instant::now() + PATIENCE;
    while lab.rex_far.state().catalog.block_type(TYPE).is_none() {
        assert!(Instant::now() < end, "the plugin did not start");
        app.rest();
    }
    let action = |name| lab.rex_far.state().catalog.action(name).is_some();
    assert!(action("client.tab.close") && action("client.tab.other"));
    let spec = rex_client::BlockSpec::new(TYPE);
    lab.rex_far.new_window(&lab.theirs, &spec, true).unwrap();
    app.rest_for(Duration::from_secs(1));

    app.key(0, "ctrl-shift-p");
    app.rest();
    let (_, items) = page(&mut app);
    assert!(items.contains(&"Its Own".to_owned()), "{items:?}");
    assert!(!items.contains(&"Harmless".to_owned()), "{items:?}");
}

/// This computer has no such plugin.
#[gpui::test]
#[ignore = "needs the rex command"]
fn the_plugins_of_a_host_have_their_actions(cx: &mut TestAppContext) {
    let (lab, mut app, _) = Lab::open(cx);
    let write = |name: &str, text| std::fs::write(lab.far.folder.join(name), text).unwrap();
    write("notes.lua", PLUGIN);
    write("init.lua", INIT);
    super::keys::reload(&lab.rex_far);
    let end = Instant::now() + PATIENCE;
    while lab.rex_far.state().catalog.block_type(NOTES).is_none() {
        assert!(Instant::now() < end, "the plugin did not start");
        app.rest();
    }
    let spec = rex_client::BlockSpec::new(NOTES);
    let (_, block) = lab.rex_far.new_window(&lab.theirs, &spec, true).unwrap();
    app.rest_for(Duration::from_secs(1));
    let flavor = |workspace: &mut Workspace, cx: &gpui::App| {
        workspace.current_block(cx).map(|block| block.flavor)
    };
    assert_eq!(
        app.workspace(0, |workspace, _, cx| flavor(workspace, cx))
            .as_deref(),
        Some(NOTES)
    );

    app.key(0, "ctrl-shift-p");
    app.rest();
    let (_, items) = page(&mut app);
    assert!(items.contains(&"Count to Ten".to_owned()), "{items:?}");
    let window = app.windows[0];
    app.cx.simulate_input(window, "count to ten");
    app.key(0, "enter");
    app.rest();
    let screen = lab
        .rex_far
        .call_block(&lab.theirs, &block, "format", json!({}));
    let screen = screen.wait().unwrap();
    assert!(screen.to_string().contains("notes 10"), "{screen}");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_palette_says_what_the_programs_of_every_host_do(cx: &mut TestAppContext) {
    let (lab, mut app, _) = Lab::open(cx);
    app.enter(&HERE);
    app.key(0, "ctrl-shift-p");
    app.rest();
    let detail = |app: &mut TestApp| {
        app.workspace(0, |workspace, _, cx| {
            let page = workspace.picker().unwrap().0.read(cx).page();
            let tab = lab.rex_far.state().session(&lab.theirs).unwrap().windows[0].clone();
            let mut items = page.sections.iter().flat_map(|section| &section.items);
            let of_studio = |item: &&dinorex_ui::picker::Item| {
                item.id.starts_with("tab:") && item.keywords.contains(tab.id.as_str())
            };
            let item = items.find(of_studio).expect("the tab of Studio");
            item.detail.clone().unwrap_or_default().to_string()
        })
    };
    assert_eq!(detail(&mut app), "");
    let state = lab.rex_far.state();
    let pane = state.session(&lab.theirs).unwrap().blocks().next();
    let pane = pane.unwrap().id.clone();
    let text = Input::Text(status("working", "Build") + "\n");
    lab.rex_far.input(&lab.theirs, &pane, &text).unwrap();
    app.rest_for(Duration::from_secs(1));
    assert_eq!(detail(&mut app), "Working");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_sidebar_starts_sessions_on_a_host(cx: &mut TestAppContext) {
    let (lab, mut app, host) = Lab::open(cx);
    app.enter(&HERE);
    let labels = |app: &mut TestApp, host: &HostId| {
        app.workspace(0, |workspace, _, cx| {
            let items = crate::menu::host_items(host, workspace, cx);
            let labels = items.into_iter().filter_map(|item| match item {
                crate::menu::Item::Action {
                    label,
                    enabled: true,
                    ..
                } => Some(label.to_string()),
                _ => None,
            });
            labels.collect::<Vec<_>>()
        })
    };
    for label in ["New Session", "Edit Host\u{2026}", "Remove Host\u{2026}"] {
        assert!(
            labels(&mut app, &host).contains(&label.to_owned()),
            "{label}"
        );
    }
    let here = labels(&mut app, &HERE);
    assert!(here.contains(&"New Session".to_owned()));
    assert!(!here.contains(&"Remove Host\u{2026}".to_owned()));

    let shell = app.windows[0].downcast::<Shell>().unwrap();
    let start = |shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
        shell
            .sidebar()
            .clone()
            .update(cx, |sidebar, cx| sidebar.new_session_on(&host, window, cx));
    };
    shell.update(app.cx, start).unwrap();
    app.rest();
    let (shown, session) = app.place();
    assert_eq!(shown, host);
    assert!(session.is_some() && session != Some(lab.theirs.clone()));
    assert_eq!(lab.rex_here.state().sessions.len(), 1);
}
