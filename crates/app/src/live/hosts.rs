//! Several servers at once, as if each one was on another computer.

use super::*;
use crate::hosts::{self, HERE, HostId, HostStatus, Look};
use crate::notify::{self, Notification, Order, Outputs};
use crate::request::Request;
use crate::rex_link::RexLink;
use dinorex_ui::Icon;
use futures::channel::mpsc::unbounded;
use gpui::App;
use serde_json::{Value, json};
use std::os::unix::net::UnixListener;
use std::sync::mpsc::channel;

impl TestApp<'_> {
    pub fn add_host(&mut self, name: &str, socket: &Path) -> HostId {
        let address = socket.display().to_string();
        self.cx.update(|cx| {
            let hosts = hosts::shared(cx).clone();
            hosts.update(cx, |hosts, cx| {
                hosts.add(name, &address, Look::default(), cx).unwrap()
            })
        })
    }

    pub fn change_hosts(
        &mut self,
        change: impl FnOnce(&mut hosts::Hosts, &mut Context<hosts::Hosts>),
    ) {
        self.cx
            .update(|cx| hosts::shared(cx).clone().update(cx, change));
    }

    pub fn status(&mut self, host: &HostId) -> HostStatus {
        let status = |cx: &mut App| hosts::status(hosts::get(host, cx).unwrap(), cx);
        self.cx.update(status)
    }

    #[track_caller]
    pub fn wait_host(&mut self, host: &HostId, what: &str, done: impl Fn(&HostStatus) -> bool) {
        let end = Instant::now() + PATIENCE;
        loop {
            let status = self.status(host);
            if done(&status) {
                return;
            }
            assert!(Instant::now() < end, "waited for {what}: {status:?}");
            self.settle();
        }
    }

    /// Waits for the question about the server of this host, and says that it is the right one.
    #[track_caller]
    pub fn agree(&mut self, host: &HostId, twin: Option<&str>) {
        self.wait_host(host, "the question", |status| {
            matches!(status, HostStatus::Doubt(_))
        });
        let HostStatus::Doubt(doubt) = self.status(host) else {
            unreachable!();
        };
        assert_eq!(doubt.twin.as_deref(), twin);
        self.change_hosts(|hosts, cx| hosts.accept(host, &doubt, cx));
    }

    pub fn enter(&mut self, host: &HostId) {
        self.workspace(0, |workspace, window, cx| {
            workspace.go_to_host(host, window, cx)
        });
        self.rest();
    }

    /// Types in the terminal on screen, and waits for its program to answer.
    #[track_caller]
    pub fn types(&mut self, rex: &Rex, session: &SessionId, text: &str) {
        let end = Instant::now() + PATIENCE;
        let window = self.windows[0];
        let pane = self.workspace(0, |workspace, _, cx| workspace.current_pane(cx).unwrap().1);
        self.cx.simulate_input(window, text);
        self.cx.simulate_keystrokes(window, "enter");
        loop {
            let screen = rex.call_block(session, &pane, "format", json!({}));
            let screen = screen.wait().unwrap()["content"].to_string();
            // What is typed, then what `cat` gives back.
            if screen.matches(text).count() == 2 {
                return;
            }
            assert!(Instant::now() < end, "no {text:?} in {screen}");
            self.rest();
        }
    }

    /// The host and the session on screen.
    pub fn place(&mut self) -> (HostId, Option<SessionId>) {
        self.workspace(0, |workspace, _, cx| {
            let session = workspace.session_id().cloned();
            (workspace.host(cx).clone(), session)
        })
    }
}

/// A program of the server asks the app, as `rex open` does.
pub fn ask(
    app: &mut TestApp,
    host: &HostId,
    rex: &Rex,
    action: &str,
    args: Value,
) -> Result<(), String> {
    let client = app.cx.update(|cx| {
        let core = hosts::get(host, cx).unwrap().core.clone().unwrap();
        let server = core.read(cx).state().server.clone();
        server.unwrap().client_id.clone()
    });
    let asked = json!({"client_id": client, "action": action, "args": args});
    let reply = rex.call("client.perform", asked);
    let waiting = std::thread::spawn(move || reply.wait());
    app.rest();
    match waiting.join().unwrap() {
        Ok(_) => Ok(()),
        Err(Error::Server { message, .. }) => Err(message),
        Err(error) => panic!("{error}"),
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_window_goes_from_a_host_to_another(cx: &mut TestAppContext) {
    let (here, far) = (Server::start(), Server::start());
    let (rex_here, rex_far) = (TestApp::other(&here), TestApp::other(&far));
    let (session, _) = session(&rex_here, 2);
    let (far_session, far_tabs) = super::session(&rex_far, 1);
    let mut app = TestApp::open(&here.socket(), vec![showing(&session)], cx);
    let host = app.add_host("Studio", &far.socket());
    app.wait_host(&host, "the connection", HostStatus::is_connected);
    assert_eq!(app.place(), (HERE, Some(session.clone())));

    app.enter(&host);
    assert_eq!(app.place(), (host.clone(), Some(far_session.clone())));
    assert_eq!(app.tab(0).as_ref(), far_tabs.first());
    app.run(0, "client.tab.new");
    app.rest();
    assert_eq!(
        TestApp::server_tabs(&rex_far, &far_session).unwrap().len(),
        2
    );
    assert_eq!(TestApp::server_tabs(&rex_here, &session).unwrap().len(), 2);

    app.enter(&HERE);
    assert_eq!(app.place(), (HERE, Some(session)));
    app.enter(&host);
    app.change_hosts(|hosts, cx| hosts.disconnect(&host, cx));
    app.rest();
    assert_eq!(app.status(&host), HostStatus::Disconnected);
    assert_eq!(app.place().0, host, "the window stays, and says so");
    let tabs = TestApp::server_tabs(&rex_far, &far_session);
    assert_eq!(tabs.unwrap().len(), 2, "the sessions go on");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn hosts_that_do_not_answer_slow_nobody(cx: &mut TestAppContext) {
    let (here, far) = (Server::start(), Server::start());
    let (session, _) = session(&TestApp::other(&here), 1);
    let mut app = TestApp::open(&here.socket(), vec![showing(&session)], cx);
    // It takes the connections and says nothing.
    let stalled = here.folder.join("stalled.sock");
    let _listener = UnixListener::bind(&stalled).unwrap();
    let stalled = app.add_host("Stalled", &stalled);
    let dead = app.add_host("Dead", &here.folder.join("nothing.sock"));
    let start = Instant::now();
    let host = app.add_host("Studio", &far.socket());
    app.wait_host(&host, "the connection", HostStatus::is_connected);
    assert!(start.elapsed() < Duration::from_secs(2));
    app.wait_host(&dead, "the error", |status| {
        matches!(status, HostStatus::Offline(_))
    });
    assert!(!app.status(&stalled).is_connected());
    // The page that says what is wrong with the dead one.
    // No key counts on a page that has just opened by itself.
    app.rest_for(2 * dinorex_ui::CALM);
    app.key(0, "escape");
    app.run(0, "client.tab.new");
    app.wait("the tab", |state| {
        state.session(&session).unwrap().windows.len() == 2
    });
    app.change_hosts(|hosts, cx| hosts.remove(&stalled, cx));
    app.rest();
    assert!(app.status(&host).is_connected());
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn two_addresses_of_one_server_connect_once(cx: &mut TestAppContext) {
    let (here, far) = (Server::start(), Server::start());
    let proxy = Proxy::start(&far);
    let mut app = TestApp::open(&here.socket(), vec![WindowMemory::default()], cx);
    let first = app.add_host("First", &far.socket());
    app.wait_host(&first, "the connection", HostStatus::is_connected);
    let second = app.add_host("Second", &proxy.socket);
    app.agree(&second, Some("First"));
    let same = HostStatus::SameAs("First".into());
    app.wait_host(&second, "the other one", |status| *status == same);
    assert!(app.status(&first).is_connected());

    app.change_hosts(|hosts, cx| hosts.disconnect(&first, cx));
    app.wait_host(&second, "its turn", HostStatus::is_connected);
    let own = app.add_host("This one", &{
        let folder = here.folder.join("again.sock");
        std::os::unix::fs::symlink(here.socket(), &folder).unwrap();
        folder
    });
    app.agree(&own, Some("This Computer"));
    let same = HostStatus::SameAs("This Computer".into());
    app.wait_host(&own, "this computer", |status| *status == same);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn another_server_at_the_address_asks_first(cx: &mut TestAppContext) {
    let (here, far, other) = (Server::start(), Server::start(), Server::start());
    let (known, _) = session(&TestApp::other(&far), 1);
    let (new, _) = session(&TestApp::other(&other), 1);
    let address = here.folder.join("studio.sock");
    std::os::unix::fs::symlink(far.socket(), &address).unwrap();
    let mut app = TestApp::open(&here.socket(), vec![WindowMemory::default()], cx);
    let host = app.add_host("Studio", &address);
    app.wait_host(&host, "the connection", HostStatus::is_connected);
    app.key(0, "escape");
    app.enter(&host);

    std::fs::remove_file(&address).unwrap();
    std::os::unix::fs::symlink(other.socket(), &address).unwrap();
    drop(far);
    app.wait_host(&host, "the question", HostStatus::needs_user);
    app.rest();
    assert_eq!(app.place(), (host.clone(), Some(known)));
    app.agree(&host, None);
    app.wait_host(&host, "the new one", HostStatus::is_connected);
    app.rest();
    assert_eq!(app.place(), (host, Some(new)));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_host_that_comes_back_shows_its_sessions_again(cx: &mut TestAppContext) {
    let (here, far) = (Server::start(), Server::start());
    let rex = TestApp::other(&far);
    let (session, tabs) = session(&rex, 2);
    let proxy = Proxy::start(&far);
    let mut app = TestApp::open(&here.socket(), vec![WindowMemory::default()], cx);
    let (orders, heard) = channel();
    let (sounds, _sounds) = channel();
    let (_answers, events) = unbounded();
    let outputs = Outputs {
        desktop: orders,
        sounds,
        events,
    };
    app.cx.update(|cx| notify::start_with(outputs, cx));
    let host = app.add_host("Studio", &proxy.socket);
    app.wait_host(&host, "the connection", HostStatus::is_connected);
    app.enter(&host);
    app.types(&rex, &session, "before");

    // No window is in front: it is told on the desktop, with the name of the host.
    let state = rex.state();
    let tab = state.session(&session).unwrap().window(&tabs[1]).unwrap();
    let pane = tab.blocks().next().unwrap().id.clone();
    let done = json!({"data": "\x1b]7501;state=done:msg=T0s=\x1b\\\n"});
    let written = rex.call_block(&session, &pane, "write", done);
    written.wait().unwrap();
    app.rest();
    let told: Vec<Order> = heard.try_iter().collect();
    let [Order::Show(Notification { body, .. })] = &told[..] else {
        panic!("one notification: {told:?}");
    };
    assert!(body.lines().next().unwrap().ends_with("Studio"), "{body}");

    proxy.cut();
    app.rest();
    app.wait_host(&host, "the way back", HostStatus::is_connected);
    app.rest_for(Duration::from_secs(1));
    app.types(&rex, &session, "after");
    assert_eq!(app.place(), (host, Some(session)));
    let told: Vec<Order> = heard.try_iter().collect();
    assert_eq!(told, [], "old news");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_remote_host_cannot_use_the_app(cx: &mut TestAppContext) {
    let (here, far) = (Server::start(), Server::start());
    let rex = TestApp::other(&far);
    session(&rex, 1);
    let mut app = TestApp::open(&here.socket(), vec![WindowMemory::default()], cx);
    let host = app.add_host("Studio", &far.socket());
    app.wait_host(&host, "the connection", HostStatus::is_connected);
    app.rest();
    // The settings of these tests let this computer do it.
    for action in ["client.window.new", "client.settings", "client.host.add"] {
        let why = ask(&mut app, &host, &rex, action, json!({})).unwrap_err();
        assert!(why.contains("off for remote hosts"), "{action}: {why}");
    }
    assert_eq!(app.window_count(), 1);
    let open = "client.url.open";
    for url in ["file:///etc/passwd", "javascript:1", ""] {
        ask(&mut app, &host, &rex, open, json!({ "url": url })).unwrap_err();
        assert_eq!(app.notice(0), None, "{url}");
    }
    ask(
        &mut app,
        &host,
        &rex,
        open,
        json!({"url": "https://a.example/"}),
    )
    .unwrap();
    assert_eq!(app.cx.opened_url(), None, "the user decides");
    assert_eq!(app.notice(0).unwrap(), "Studio Wants to Open a Link");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_settings_test_and_change_a_host(cx: &mut TestAppContext) {
    let (here, far) = (Server::start(), Server::start());
    session(&TestApp::other(&far), 1);
    let mut app = TestApp::open(&here.socket(), vec![WindowMemory::default()], cx);
    let first = app.add_host("Studio", &far.socket());
    let second = app.add_host("Attic", &here.folder.join("nothing.sock"));
    app.wait_host(&first, "the connection", HostStatus::is_connected);
    app.key(0, "escape");
    app.workspace(0, |workspace, window, cx| {
        workspace.edit_host(Some(first.clone()), window, cx)
    });
    let page = app.workspace(0, |workspace, _, cx| {
        workspace.settings().unwrap().read(cx).hosts().clone()
    });
    // A test does not disturb the host, which is connected.
    app.cx
        .update(|cx| page.update(cx, |page, cx| page.start_test(cx)));
    let end = Instant::now() + PATIENCE;
    loop {
        let result = app.cx.update(|cx| page.read(cx).test_result());
        if let Some((works, text)) = result {
            assert!(works, "{text}");
            break;
        }
        assert!(Instant::now() < end);
        app.settle();
    }
    assert!(app.status(&first).is_connected());

    app.change_hosts(|hosts, cx| {
        let address = far.socket().display().to_string();
        let look = Look {
            color: "green",
            icon: "cloud",
        };
        hosts.edit(&first, "Workshop", &address, look, cx).unwrap();
        let taken = hosts.edit(&second, "workshop", &address, Look::default(), cx);
        assert!(taken.is_err(), "two hosts with one name");
        hosts.move_to(&second, 0, cx);
    });
    app.rest();
    // Another name does not cut the connection.
    assert!(app.status(&first).is_connected());
    let names = app.cx.update(|cx| {
        let names = hosts::list(cx).iter().map(|host| host.name().to_string());
        names.collect::<Vec<_>>()
    });
    assert_eq!(names[1..], ["Attic", "Workshop"]);
    let icon = |id: &HostId, app: &TestApp| app.cx.read(|cx| hosts::get(id, cx).unwrap().icon());
    assert_eq!(icon(&first, &app), Icon::Cloud);
    assert_eq!(icon(&second, &app), Icon::Server);
}

/// A link from outside does not say its host: it is about this computer, and so is the server that
/// Restart Server… is about.
#[gpui::test]
#[ignore = "needs the rex command"]
fn a_link_and_a_restart_are_about_this_computer(cx: &mut TestAppContext) {
    let (here, far) = (Server::start(), Server::start());
    let (mine, _) = session(&TestApp::other(&here), 1);
    let (theirs, _) = session(&TestApp::other(&far), 1);
    let mut app = TestApp::open(&here.socket(), vec![WindowMemory::default()], cx);
    let host = app.add_host("Studio", &far.socket());
    app.wait_host(&host, "the connection", HostStatus::is_connected);
    app.key(0, "escape");
    app.enter(&host);
    assert_eq!(app.place(), (host.clone(), Some(theirs.clone())));

    let open = |app: &mut TestApp, session: &SessionId| {
        let link = RexLink::Session(session.clone());
        app.cx.update(|cx| Request::OpenLink(link).answer(cx));
        app.rest();
    };
    open(&mut app, &mine);
    assert_eq!(app.place(), (HERE, Some(mine.clone())));
    // One of another host shows nothing, and says so.
    app.cx.executor().advance_clock(Duration::from_secs(2));
    app.enter(&host);
    open(&mut app, &theirs);
    assert_eq!(app.place(), (HERE, Some(mine)));
    assert_eq!(app.notice(0).as_deref(), Some("The Link Goes Nowhere"));

    // The socket of a saved host is not one to start a server on.
    app.enter(&host);
    let far_core = app.workspace(0, |workspace, _, _| workspace.core().clone());
    app.cx
        .update(|cx| far_core.update(cx, Core::restart_server));
    app.rest();
    assert!(app.status(&host).is_connected());
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn one_port_is_forwarded_from_two_hosts(cx: &mut TestAppContext) {
    let servers = [Server::start(), Server::start(), Server::start()];
    for server in &servers {
        session(&TestApp::other(server), 1);
    }
    let mut app = TestApp::open(&servers[0].socket(), vec![WindowMemory::default()], cx);
    let studio = app.add_host("Studio", &servers[1].socket());
    let attic = app.add_host("Attic", &servers[2].socket());
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    for host in [&studio, &attic] {
        app.wait_host(host, "the connection", HostStatus::is_connected);
        app.key(0, "escape");
        app.enter(host);
        app.run(0, "client.host.forward_port");
        app.cx.simulate_input(app.windows[0], &port);
        app.key(0, "enter");
        app.rest();
    }
    let open = |app: &mut TestApp| {
        app.cx.update(|cx| {
            let open = crate::tunnels::shared(cx).read(cx).open().iter();
            open.map(|forward| forward.server.clone())
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(open(&mut app), [studio, attic]);
    app.run(0, "client.host.close_port_forward");
    app.key(0, "down");
    app.key(0, "down");
    app.key(0, "enter");
    assert_eq!(open(&mut app), Vec::<HostId>::new());
}
