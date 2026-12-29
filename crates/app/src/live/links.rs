//! Links to a place of the app.

use super::*;
use crate::rex_link::RexLink;
use dinorex_ui::settings::list::Page;

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_link_shows_a_tab_a_session_and_a_setting(cx: &mut TestAppContext) {
    let server = Server::start();
    let rex = TestApp::other(&server);
    let (first, _) = session(&rex, 1);
    let (second, tabs) = session(&rex, 3);
    // The link comes before the state of the server.
    let mut app = TestApp::open(&server.socket(), vec![showing(&first)], cx);
    let mut open = |link: &str| {
        let link = RexLink::read(link).unwrap();
        app.workspace(0, |workspace, window, cx| {
            workspace.open_rex_link(link, window, cx)
        });
        app.rest();
        let session = app.workspace(0, |workspace, _, _| workspace.session_id().cloned());
        (session, app.tab(0), app.notice(0))
    };
    let link = format!("rex://tab/{}", tabs[2]);
    let there = (Some(second.clone()), Some(tabs[2].clone()));
    assert_eq!(open(&link), (there.0.clone(), there.1.clone(), None));
    let (session, _, notice) = open(&format!("rex://session/{first}"));
    assert_eq!((session, notice), (Some(first.clone()), None));
    let (session, _, notice) = open("rex://session/nothing");
    assert_eq!(session, Some(first));
    assert_eq!(notice.as_deref(), Some("The Link Goes Nowhere"));
    open("rex://settings/terminal/cursor");
    let page = app.workspace(0, |workspace, _, cx| {
        workspace.settings().map(|screen| screen.read(cx).page())
    });
    assert_eq!(page, Some(Page::Terminal));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_link_waits_a_moment_for_the_server(cx: &mut TestAppContext) {
    let mut server = Server::start();
    let rex = TestApp::other(&server);
    let (first, _) = session(&rex, 1);
    let (second, _) = session(&rex, 1);
    let mut app = TestApp::open(&server.socket(), vec![showing(&first)], cx);
    let wait = |app: &mut TestApp, seconds: u64| {
        app.cx
            .executor()
            .advance_clock(Duration::from_secs(seconds));
        app.rest();
        let session = app.workspace(0, |workspace, _, _| workspace.session_id().cloned());
        (session, app.notice(0))
    };
    let open = |app: &mut TestApp| {
        let link = RexLink::Session(second.clone());
        app.workspace(0, |workspace, window, cx| {
            workspace.open_rex_link(link, window, cx)
        });
    };
    server.stop();
    app.wait("the cut", |state| !state.is_connected());
    open(&mut app);
    let (session, notice) = wait(&mut app, 1);
    assert_eq!(session, Some(first.clone()));
    assert_eq!(notice.as_deref(), Some("The Link Waits for the Server"));
    assert!(app.workspace(0, |workspace, _, _| workspace.linked.is_some()));
    let (_, notice) = wait(&mut app, 9);
    assert_eq!(notice.as_deref(), Some("The Link Was Dropped"));
    // The user is not taken away from what they do since.
    assert!(app.workspace(0, |workspace, _, _| workspace.linked.is_none()));
}
