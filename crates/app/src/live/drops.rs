//! What is left on the server and on screen after a drop, also when the server refuses it.

use super::*;
use crate::drag::{Carried, Drag, PaneSpot, Target, drag};
use gpui::{Modifiers, MouseButton, MouseUpEvent, PlatformInput, Point};

impl TestApp<'_> {
    /// Releases this in a window, as at the end of a drag from the window `from`.
    fn drop_from(&mut self, from: Place, to: Place, carried: Carried, target: Target) {
        let load = self.workspace(from, |workspace, _, cx| {
            workspace.load(carried, Point::default(), cx)
        });
        self.workspace(to, |workspace, window, cx| {
            workspace.land(load, target, window, cx)
        });
        self.rest();
    }

    /// The mouse lifts this in a window.
    fn lift(&mut self, window: Place, carried: Carried) {
        self.workspace(window, |workspace, window, cx| {
            let load = workspace.load(carried, Point::default(), cx);
            let lift = |drag: &mut Drag, cx: &mut Context<Drag>| {
                drag.lift(load, Point::default(), window, cx)
            };
            drag(cx).update(cx, lift);
        });
        self.rest();
    }

    fn is_carrying(&mut self) -> bool {
        self.cx.update(|cx| drag(cx).read(cx).carried().is_some())
    }

    fn release_button(&mut self, window: Place, button: MouseButton) {
        let input = MouseUpEvent {
            button,
            position: Point::default(),
            modifiers: Modifiers::default(),
            click_count: 1,
        };
        let release = |_, window: &mut Window, cx: &mut gpui::App| {
            window.dispatch_event(PlatformInput::MouseUp(input), cx);
        };
        self.windows[window].update(self.cx, release).unwrap();
        self.rest();
    }

    /// The panes of each tab of a session on the server.
    fn server_panes(rex: &Rex, session: &SessionId) -> Vec<Vec<BlockId>> {
        let view = rex.call("session.view", serde_json::json!({ "session_id": session }));
        let view: Session = serde_json::from_value(view.wait().unwrap()).unwrap();
        let panes = |tab: &rex_client::Window| {
            let layout = tab.tiled().and_then(|layer| layer.layout.as_ref());
            let blocks = layout.map(|layout| layout.blocks().into_iter().cloned().collect());
            blocks.unwrap_or_default()
        };
        view.windows.iter().map(panes).collect()
    }
}

/// An app on a session with this many tabs, the first one with two panes.
fn open<'a>(
    server: &Server,
    rex: &Rex,
    tabs: usize,
    windows: usize,
    cx: &'a mut TestAppContext,
) -> (TestApp<'a>, SessionId, Vec<Vec<BlockId>>) {
    let (session, _) = session(rex, tabs);
    let first = TestApp::server_panes(rex, &session)[0][0].clone();
    let split = NewSplit {
        anchor: Anchor::Block(first),
        direction: Direction::Horizontal,
        side: Side::After,
        ratio: 0.5,
        block: cat(),
        focus: false,
    };
    rex.split(&session, &split).unwrap();
    let mut app = TestApp::open(&server.socket(), vec![showing(&session); windows], cx);
    app.rest();
    let panes = TestApp::server_panes(rex, &session);
    assert_eq!(panes[0].len(), 2);
    (app, session, panes)
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_pane_dropped_between_tabs_gets_its_own(cx: &mut TestAppContext) {
    let server = Server::start();
    let rex = TestApp::other(&server);
    let (mut app, session, panes) = open(&server, &rex, 2, 1, cx);
    let second = TestApp::server_tabs(&rex, &session).unwrap()[1].clone();
    let carried = Carried::Pane(session.clone(), panes[0][1].clone());
    app.drop_from(0, 0, carried, Target::Gap(session.clone(), Some(second)));

    let [kept, moved] = [0, 1].map(|index| vec![panes[0][index].clone()]);
    let found = TestApp::server_panes(&rex, &session);
    assert_eq!(found, [kept, moved, panes[1].clone()]);
    let tabs = TestApp::server_tabs(&rex, &session).unwrap();
    assert_eq!(app.tab(0).as_ref(), Some(&tabs[1]), "its tab is on screen");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_pane_goes_along_all_the_others_or_swaps(cx: &mut TestAppContext) {
    let server = Server::start();
    let rex = TestApp::other(&server);
    let (mut app, session, panes) = open(&server, &rex, 1, 1, cx);
    let [one, two] = [0, 1].map(|index| panes[0][index].clone());
    let carried = Carried::Pane(session.clone(), one.clone());
    let swap = Target::Panes(PaneSpot::Swap(two.clone()));
    app.drop_from(0, 0, carried.clone(), swap);
    let swapped = vec![two.clone(), one.clone()];
    assert_eq!(TestApp::server_panes(&rex, &session), [swapped]);

    let along = Target::Panes(PaneSpot::Along(Toward::Left));
    app.drop_from(0, 0, carried, along);
    assert_eq!(TestApp::server_panes(&rex, &session), [vec![one, two]]);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn picked_tabs_become_panes_in_their_order(cx: &mut TestAppContext) {
    let server = Server::start();
    let rex = TestApp::other(&server);
    let (mut app, session, panes) = open(&server, &rex, 3, 1, cx);
    let tabs = TestApp::server_tabs(&rex, &session).unwrap();
    let carried = Carried::Tabs(session.clone(), tabs[1..].to_vec());
    let last = PaneSpot::Along(Toward::Right);
    app.drop_from(0, 0, carried, Target::Panes(last));
    assert_eq!(TestApp::server_panes(&rex, &session), [panes.concat()]);
}

impl TestApp<'_> {
    /// Opens a window for the tab, as a drag out of the window does. Gives its place.
    pub fn tear_off(&mut self, session: &SessionId, tab: &WindowId) -> Place {
        let carried = Carried::Tabs(session.clone(), vec![tab.clone()]);
        self.workspace(0, |workspace, _, cx| workspace.tear_off(carried, cx));
        self.rest();
        let known = self.windows.clone();
        let new = |window: &AnyWindowHandle| !known.contains(window);
        self.windows
            .extend(self.cx.windows().into_iter().filter(new));
        self.windows.len() - 1
    }

    fn is_elsewhere(&mut self, tab: &WindowId) -> bool {
        self.workspace(0, |workspace, _, cx| workspace.is_elsewhere(tab, cx))
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_torn_tab_has_its_window_until_it_is_dropped_back(cx: &mut TestAppContext) {
    let server = Server::start();
    let rex = TestApp::other(&server);
    let (mut app, session, panes) = open(&server, &rex, 2, 1, cx);
    let tabs = TestApp::server_tabs(&rex, &session).unwrap();
    let torn = app.tear_off(&session, &tabs[0]);
    assert_eq!(app.window_count(), 2);
    assert_eq!(app.tab(torn).as_ref(), Some(&tabs[0]));
    assert_eq!(app.tab(0).as_ref(), Some(&tabs[1]));
    assert!(app.is_elsewhere(&tabs[0]), "it keeps its place in the bar");
    assert_eq!(TestApp::server_panes(&rex, &session), panes);

    // Its window shows no other tab.
    app.run(torn, "client.tab.next");
    app.run(torn, "client.tab.new");
    app.rest();
    assert_eq!(app.tab(torn).as_ref(), Some(&tabs[0]));
    assert_eq!(TestApp::server_tabs(&rex, &session).unwrap(), tabs);

    let carried = Carried::Tabs(session.clone(), vec![tabs[0].clone()]);
    app.drop_from(torn, 0, carried, Target::Gap(session.clone(), None));
    assert_eq!(app.window_count(), 1);
    assert_eq!(app.tab(0), Some(tabs[0].clone()));
    assert!(!app.is_elsewhere(&tabs[0]));
    let order = TestApp::server_tabs(&rex, &session).unwrap();
    assert_eq!(order, [tabs[1].clone(), tabs[0].clone()]);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_only_tab_comes_back_when_its_window_closes(cx: &mut TestAppContext) {
    let server = Server::start();
    let rex = TestApp::other(&server);
    let (mut app, session, _) = open(&server, &rex, 1, 1, cx);
    let tab = TestApp::server_tabs(&rex, &session).unwrap().remove(0);
    let torn = app.tear_off(&session, &tab);
    assert_eq!(app.tab(0).as_ref(), Some(&tab), "the first window says so");
    assert!(app.is_elsewhere(&tab));
    app.run(torn, "client.window.close");
    app.rest();
    assert_eq!(app.window_count(), 1);
    assert!(!app.is_elsewhere(&tab));

    app.tear_off(&session, &tab);
    app.run(0, "dinorex.tab.restore");
    app.rest();
    assert_eq!(app.window_count(), 1);
    assert!(!app.is_elsewhere(&tab));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_window_goes_away_with_its_only_tab(cx: &mut TestAppContext) {
    let server = Server::start();
    let rex = TestApp::other(&server);
    let (mut app, session, _) = open(&server, &rex, 3, 1, cx);
    let tabs = TestApp::server_tabs(&rex, &session).unwrap();
    app.tear_off(&session, &tabs[1]);
    let last = app.tear_off(&session, &tabs[2]);
    app.run(0, "client.window.close");
    let close = |app: &mut TestApp, tab: &WindowId| {
        rex.close_window(&session, tab, Duration::ZERO).unwrap();
        app.rest();
    };
    close(&mut app, &tabs[1]);
    assert_eq!(app.window_count(), 1);
    // The last window does not leave the user without any.
    close(&mut app, &tabs[2]);
    assert_eq!(app.window_count(), 1);
    assert_eq!(app.tab(last).as_ref(), Some(&tabs[0]));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_refused_drop_leaves_everything_as_it_was(cx: &mut TestAppContext) {
    // The other session is full: it refuses the tabs, and the pane that would be a tab.
    let server = Server::with(&["--max-windows", "2"]);
    let rex = TestApp::other(&server);
    let (full, _) = session(&rex, 2);
    let (mut app, session, panes) = open(&server, &rex, 2, 1, cx);
    let tabs = TestApp::server_tabs(&rex, &session).unwrap();
    let full_panes = TestApp::server_panes(&rex, &full);

    let pane = Carried::Pane(session.clone(), panes[0][1].clone());
    let both = Carried::Tabs(session.clone(), tabs.clone());
    for carried in [pane, both] {
        app.drop_from(0, 0, carried, Target::Session(full.clone()));
        assert_eq!(TestApp::server_panes(&rex, &session), panes);
        assert_eq!(TestApp::server_tabs(&rex, &session).unwrap(), tabs);
        assert_eq!(TestApp::server_panes(&rex, &full), full_panes);
        assert_eq!(app.state().session(&session).unwrap().windows.len(), 2);
        assert!(app.notice(0).is_some(), "the user is told");
        assert_eq!(app.tab(0).as_ref(), Some(&tabs[0]), "back on its tab");
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_session_that_gets_its_tab_back_stays(cx: &mut TestAppContext) {
    let server = Server::start();
    let rex = TestApp::other(&server);
    let (other, _) = session(&rex, 1);
    let (session, _) = session(&rex, 1);
    let proxy = Proxy::start(&server);
    let mut app = TestApp::open(&proxy.socket, vec![showing(&session)], cx);
    app.rest();
    let tabs = TestApp::server_tabs(&rex, &session).unwrap();
    let panes = TestApp::server_panes(&rex, &session);
    // The app has the time to see that the session is empty.
    proxy.slow_down(Duration::from_millis(20));
    let gone = rex_client::Place {
        anchor: Anchor::Block(BlockId::new("block:gone")),
        direction: Direction::Horizontal,
        side: Side::After,
        ratio: 0.5,
    };
    let core = app.core.clone();
    core.update(app.cx, |core, cx| {
        core.act(cx, |rex| {
            rex.carry_windows_into(&session, &tabs, &other, &gone)
        })
    });
    app.rest();
    assert_eq!(TestApp::server_tabs(&rex, &session), Some(tabs));
    assert_eq!(TestApp::server_panes(&rex, &session), panes);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn only_the_left_button_drops(cx: &mut TestAppContext) {
    let server = Server::start();
    let rex = TestApp::other(&server);
    let (mut app, session, _) = open(&server, &rex, 2, 1, cx);
    let tabs = TestApp::server_tabs(&rex, &session).unwrap();
    app.lift(0, Carried::Tabs(session, vec![tabs[0].clone()]));
    app.release_button(0, MouseButton::Right);
    assert!(app.is_carrying());
    app.release_button(0, MouseButton::Left);
    assert!(!app.is_carrying());
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_drag_ends_with_the_window_it_comes_from(cx: &mut TestAppContext) {
    let server = Server::start();
    let rex = TestApp::other(&server);
    let (mut app, session, panes) = open(&server, &rex, 2, 2, cx);
    let tabs = TestApp::server_tabs(&rex, &session).unwrap();
    app.lift(0, Carried::Tabs(session.clone(), vec![tabs[0].clone()]));
    let close = |_, window: &mut Window, _: &mut gpui::App| window.remove_window();
    app.windows[0].update(app.cx, close).unwrap();
    app.rest();
    assert!(!app.is_carrying());
    assert_eq!(app.window_count(), 1);
    assert_eq!(TestApp::server_panes(&rex, &session), panes);
}
