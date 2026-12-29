//! The onboarding, which has a screen of ours.

use super::keys::Keyboard;
use super::*;
use crate::actions::Call;
use serde_json::json;

fn step(test: &mut Keyboard) -> String {
    let (session, pane) = test
        .app
        .workspace(0, |workspace, _, cx| workspace.current_pane(cx).unwrap());
    let state = test.rex.call_block(&session, &pane, "state", json!({}));
    state.wait().unwrap()["step"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_onboarding_ends_in_a_terminal(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let before = test.app.state().sessions.len();
    let open = Call::from("client.onboarding");
    test.perform(open.clone());
    test.app
        .wait("its session", |state| state.sessions.len() == before + 1);
    test.app.rest();
    assert_eq!(test.title(), "Welcome");
    assert_eq!(step(&mut test), "");
    for (key, expected) in [
        ("space", "look"),
        ("shift-space", ""),
        ("right", "look"),
        ("enter", "agents"),
        ("space", "keys"),
        ("left", "agents"),
        ("left", "look"),
    ] {
        test.press(key);
        assert_eq!(step(&mut test), expected, "{key}");
    }
    // There is one at a time, and it stays where it was.
    test.press("alt-t");
    test.perform(open);
    assert_eq!(test.app.state().sessions.len(), before + 1);
    assert_eq!(step(&mut test), "look");

    test.press("enter enter enter");
    test.app.rest();
    assert_ne!(test.title(), "Welcome");
    let session = test.session.clone();
    test.app
        .workspace(0, |workspace, _, cx| workspace.show_session(&session, cx));
    test.app.rest();
    test.press("o k");
    assert_eq!(test.text(), "ok");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_onboarding_opens_by_itself_the_first_time(cx: &mut TestAppContext) {
    let server = Server::start();
    let mut app = TestApp::open(&server.socket(), vec![WindowMemory::default()], cx);
    app.rest();
    let count = app.state().sessions.len();
    app.core.update(app.cx, |core, cx| {
        core.is_first_run = true;
        cx.notify();
    });
    app.wait("the onboarding", |state| state.sessions.len() == count + 1);
    app.rest();
    let title = app.workspace(0, |workspace, _, cx| {
        let block = workspace.current_block(cx).unwrap();
        workspace.core().read(cx).block_title(&block).plain()
    });
    assert_eq!(title, "Welcome");
    // Once.
    app.core.update(app.cx, |_, cx| cx.notify());
    app.rest();
    assert_eq!(app.state().sessions.len(), count + 1);
}
