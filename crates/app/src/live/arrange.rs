//! Tabs that change places, and splits that share the room.

use super::*;

#[gpui::test]
#[ignore = "needs the rex command"]
fn picked_tabs_move_together(cx: &mut TestAppContext) {
    let server = Server::start();
    let rex = TestApp::other(&server);
    let (session, tabs) = session(&rex, 4);
    let mut app = TestApp::open(&server.socket(), vec![showing(&session)], cx);
    app.rest();
    app.workspace(0, |workspace, _, cx| {
        workspace.click_tab(&session, &tabs[1], gpui::Modifiers::shift(), cx)
    });
    let order = |places: [usize; 4]| places.map(|place| tabs[place].clone()).to_vec();
    for expected in [[2, 0, 1, 3], [2, 3, 0, 1], [2, 3, 0, 1]] {
        app.run(0, "client.tab.move.forward");
        app.rest();
        let found = TestApp::server_tabs(&rex, &session).unwrap();
        assert_eq!(found, order(expected));
    }
    app.run(0, "client.tab.move.backward");
    app.rest();
    let found = TestApp::server_tabs(&rex, &session).unwrap();
    assert_eq!(found, order([2, 0, 1, 3]));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_split_that_wanted_another_ratio_is_told(cx: &mut TestAppContext) {
    let server = Server::start();
    let rex = TestApp::other(&server);
    let (session, _) = session(&rex, 1);
    let mut app = TestApp::open(&server.socket(), vec![showing(&session)], cx);
    app.rest();
    let mut split = |ratio: f64| {
        let state = app.state();
        let tab = &state.session(&session).unwrap().windows[0];
        let split = NewSplit {
            anchor: Anchor::Block(tab.blocks().next().unwrap().id.clone()),
            direction: Direction::Horizontal,
            side: Side::After,
            ratio,
            block: cat(),
            focus: false,
        };
        rex.split(&session, &split).unwrap();
        app.rest();
        app.notice(0)
    };
    // The second one is made in two halves, then all three are evened.
    assert_eq!(split(0.5), None);
    assert_eq!(split(0.5), None);
    let notice = split(0.2);
    assert_eq!(notice.as_deref(), Some("Autobalance Evened the New Split"));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_refresh_changes_nothing_that_is_right(cx: &mut TestAppContext) {
    let server = Server::start();
    let rex = TestApp::other(&server);
    let (session, tabs) = session(&rex, 2);
    let mut app = TestApp::open(&server.socket(), vec![showing(&session)], cx);
    app.rest();
    let before = app.state();
    app.run(0, "session.refresh");
    app.rest();
    let after = app.state();
    assert!(after.is_connected());
    assert_eq!(after.sessions, before.sessions);
    assert_eq!(app.tab(0).as_ref(), Some(&tabs[0]));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_tab_closes_on_both_sides_right_after_a_split(cx: &mut TestAppContext) {
    let server = Server::start();
    let rex = TestApp::other(&server);
    let (session, _) = session(&rex, 2);
    let mut app = TestApp::open(&server.socket(), vec![showing(&session)], cx);
    app.rest();
    let first = app.tab(0).unwrap();
    // The server has not answered the split when the panes close.
    app.press(0, "pane.split.right");
    app.press(0, "pane.close");
    app.press(0, "pane.close");
    app.rest();
    let tabs = TestApp::server_tabs(&rex, &session).unwrap();
    assert!(!tabs.contains(&first), "{first:?} is still in {tabs:?}");
    assert_eq!(tabs.len(), 1);
    assert_eq!(app.tab(0).as_ref(), Some(&tabs[0]));
}
