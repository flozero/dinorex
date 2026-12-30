//! What `rex do` and `init.lua` ask the app.

use super::keys::Keyboard;
use super::*;
use crate::hosts::HostStatus;
use crate::prompts::{self, Answer};
use dinorex_ui::ColorScheme;
use futures::FutureExt;
use gpui::App;
use rex_client::{Error, Prompt, PromptKind, Window as Tab};
use serde_json::{Value, json};

/// Asks as `rex do` does, while the app works. `block`: about this pane of the first session.
pub fn ask(
    test: &mut Keyboard,
    action: &str,
    args: Value,
    block: Option<&BlockId>,
) -> Result<(), String> {
    let about = match block {
        Some(block) => json!({"session_id": test.session, "block_id": block}),
        None => json!({}),
    };
    ask_about(test, action, args, about)
}

fn ask_about(
    test: &mut Keyboard,
    action: &str,
    args: Value,
    mut payload: Value,
) -> Result<(), String> {
    let core = test.app.core.clone();
    let server = core.read_with(test.app.cx, |core, _| core.state().server.clone());
    payload["client_id"] = json!(server.unwrap().client_id);
    payload["action"] = json!(action);
    payload["args"] = args;
    let reply = test.rex.call("client.perform", payload);
    let waiting = std::thread::spawn(move || reply.wait());
    test.app.rest();
    match waiting.join().unwrap() {
        Ok(_) => Ok(()),
        Err(Error::Server { message, .. }) => Err(message),
        Err(error) => panic!("{error}"),
    }
}

/// The questions of `init.lua` on screen.
fn open(test: &mut Keyboard) -> Vec<Prompt> {
    let prompts = |cx: &mut App| prompts::shared(cx).read(cx).open().to_vec();
    test.app.cx.update(prompts)
}

fn answer(test: &mut Keyboard, answer: Answer) {
    let call_id = open(test)[0].call_id.clone();
    test.app.cx.update(|cx| {
        let prompts = prompts::shared(cx).clone();
        prompts.update(cx, |prompts, cx| {
            prompts.answer(&call_id, answer, cx).detach();
        });
    });
    test.app.rest();
    assert_eq!(open(test), []);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn only_the_user_leaves_a_question(cx: &mut TestAppContext) {
    let init = r#"
        rex.action{ name = "ask", title = "Ask", run = function(ctx, args)
            local name = rex.ui.input({ title = "Name?" })
            if name then rex.client.queue("pane.rename") end
        end }
        rex.bind("alt+q", "ask")
    "#;
    let mut test = Keyboard::start(init, 1, cx);
    test.press("alt-q");
    let asked = open(&mut test);
    for action in ["pane.rename", "client.palette.toggle", "pane.close"] {
        let why = ask(&mut test, action, json!({}), None).unwrap_err();
        assert!(why.contains("question"), "{action}: {why}");
        assert_eq!(open(&mut test), asked, "{action}");
    }
    // What does not hide it can run.
    ask(&mut test, "pane.split", json!({"direction": "right"}), None).unwrap();
    // The script that has its answer can open a page of its own.
    answer(&mut test, Answer::Text("a".into()));
    let page = test
        .app
        .workspace(0, |workspace, _, _| workspace.is_picking("rename"));
    assert!(page);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_second_answer_is_not_sent(cx: &mut TestAppContext) {
    let init = r#"
        rex.action{ name = "ask", title = "Ask", run = function(ctx, args)
            rex.ui.input({ title = "Name?" })
        end }
        rex.bind("alt+q", "ask")
    "#;
    let mut test = Keyboard::start(init, 1, cx);
    test.press("alt-q");
    let call_id = open(&mut test)[0].call_id.clone();
    let replies = test.app.cx.update(|cx| {
        let prompts = prompts::shared(cx).clone();
        prompts.update(cx, |prompts, cx| {
            let answers = [Answer::Text("a".into()), Answer::Cancelled];
            answers.map(|answer| prompts.answer(&call_id, answer, cx))
        })
    });
    test.app.rest();
    // The server refuses an answer to a question that has one.
    for reply in replies {
        assert!(matches!(reply.now_or_never(), Some(Ok(()))));
    }
}

/// A tab of the first session, as the app knows it.
fn tab(test: &mut Keyboard, index: usize) -> Tab {
    let state = test.app.state();
    let session = state.session(&test.session).unwrap();
    session.window(&test.tabs[index]).unwrap().clone()
}

fn only_pane(test: &mut Keyboard, index: usize) -> BlockId {
    tab(test, index).focused_block.unwrap()
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_app_performs_actions_for_others(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let right = json!({"direction": "right"});
    ask(&mut test, "pane.split", right.clone(), None).unwrap();
    let (panes, focused) = test.panes();
    assert_eq!(panes.len(), 2);
    // About a pane that has not the focus.
    let first = panes.iter().find(|pane| **pane != focused).unwrap().clone();
    ask(&mut test, "pane.zoom", json!({}), Some(&first)).unwrap();
    let zoomed = test.app.state();
    let zoomed = zoomed.session(&test.session).unwrap().windows[0].clone();
    assert_eq!(zoomed.zoomed_block, Some(first));

    let refused = |test: &mut Keyboard, action, args| ask(test, action, args, None).unwrap_err();
    let why = refused(&mut test, "pane.resize", right.clone());
    assert!(why.contains("zoomed"), "{why}");
    let why = refused(&mut test, "client.tab.goto", json!({"index": 7}));
    assert!(why.contains("no such tab"), "{why}");
    refused(&mut test, "pane.split", json!({"direction": "in"}));
    refused(
        &mut test,
        "client.url.open",
        json!({"url": "file:///etc/passwd"}),
    );
    refused(&mut test, "pane.unknown", json!({}));

    test.app
        .change_settings(|settings| settings.allow_remote_control = false);
    let why = refused(&mut test, "pane.split", right);
    assert!(why.contains("Remote control"), "{why}");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_script_marks_tabs_and_panes(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 2, cx);
    let (hidden, pane) = (test.tabs[1].clone(), only_pane(&mut test, 1));
    let is_muted = |test: &mut Keyboard| {
        let core = test.app.core.clone();
        core.read_with(test.app.cx, |core, _| core.marks().is_muted(&hidden))
    };
    for (args, muted) in [
        (json!({"window_id": hidden, "muted": true}), true),
        (json!({"window_id": hidden, "muted": true}), true),
        (json!({"window_id": hidden}), false),
    ] {
        ask(&mut test, "client.tab.mute", args, None).unwrap();
        assert_eq!(is_muted(&mut test), muted);
    }
    for (args, unread) in [
        (json!({"window_id": hidden, "unread": true}), true),
        (json!({"block_id": pane, "unread": false}), false),
        (json!({"block_id": pane}), true),
        (json!({"window_id": hidden}), false),
    ] {
        ask(&mut test, "client.tab.unread", args.clone(), None).unwrap();
        let is_unread = test.app.workspace(0, |workspace, _, cx| {
            workspace.has_unread(std::slice::from_ref(&pane), cx)
        });
        assert_eq!(is_unread, unread, "{args}");
    }
    for name in ["window_id", "block_id"] {
        let gone = json!({ name: "gone" });
        ask(&mut test, "client.tab.unread", gone, None).unwrap_err();
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_script_changes_the_colors(cx: &mut TestAppContext) {
    if !has_private_folders("live::remote::a_script_changes_the_colors") {
        return;
    }
    let mut test = Keyboard::start("", 1, cx);
    for (mode, scheme) in [("dark", ColorScheme::Dark), ("light", ColorScheme::Light)] {
        let mode = json!({ "mode": mode });
        ask(&mut test, "client.appearance.switch_mode", mode, None).unwrap();
        let now = test.app.cx.read(|cx| Settings::get(cx).color_scheme);
        assert_eq!(now, scheme);
    }
    let file = test.folder().join("Dusk");
    std::fs::write(&file, "background = #101020\nforeground = #e0e0f0\n").unwrap();
    let theme = json!({ "path": file });
    ask(&mut test, "client.theme.import", theme, None).unwrap();
    let dark = test.app.cx.read(|cx| Settings::get(cx).dark_theme.clone());
    assert_eq!(dark, "Dusk");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_script_connects_a_host_by_its_name(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let studio = Server::start();
    let host = test.app.add_host("Studio", &studio.socket());
    let name = json!({"host": "Studio"});
    test.app
        .wait_host(&host, "the connection", HostStatus::is_connected);
    ask(&mut test, "client.host.disconnect", name.clone(), None).unwrap();
    assert_eq!(test.app.status(&host), HostStatus::Disconnected);
    ask(&mut test, "client.host.connect", name, None).unwrap();
    test.app
        .wait_host(&host, "the way back", HostStatus::is_connected);
    let other = json!({"host": "Nowhere"});
    ask(&mut test, "client.host.connect", other, None).unwrap_err();
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_questions_of_init_lua_wait_for_an_answer(cx: &mut TestAppContext) {
    let init = r#"
        rex.action{ name = "ask", title = "Ask", run = function(ctx, args)
            local name = rex.ui.input({ title = "Name?" })
            if name then rex.client.queue("pane.split", { direction = "right" }) end
        end }
        rex.bind("alt+q", "ask")
    "#;
    let mut test = Keyboard::start(init, 1, cx);
    test.press("alt-q");
    let PromptKind::Input { title, .. } = &open(&mut test)[0].kind else {
        panic!("it asks for a text");
    };
    assert_eq!(title, "Name?");
    answer(&mut test, Answer::Cancelled);
    assert_eq!(test.panes().0.len(), 1);
    test.press("alt-q");
    answer(&mut test, Answer::Text("work".into()));
    assert_eq!(test.panes().0.len(), 2);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_named_pane_is_the_one_that_acts(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 4, cx);
    test.app
        .change_settings(|settings| settings.confirm_close = ConfirmClose::Never);
    let shown = test.tabs[0].clone();
    let hidden = only_pane(&mut test, 1);
    let left = json!({"direction": "left"});
    ask(&mut test, "pane.split", left.clone(), Some(&hidden)).unwrap();
    test.press("ctrl-shift-1");
    assert_eq!(tab(&mut test, 1).blocks().count(), 2);

    // The focus of the hidden tab goes from one of its panes to the other.
    assert_ne!(only_pane(&mut test, 1), hidden);
    for (action, args) in [
        ("pane.focus", json!({"direction": "right"})),
        ("pane.focus.left", json!({})),
        ("pane.focus_next", json!({})),
        ("pane.focus_previous", json!({})),
    ] {
        let before = only_pane(&mut test, 1);
        ask(&mut test, action, args, Some(&before)).unwrap();
        assert_ne!(only_pane(&mut test, 1), before, "{action}");
        test.press("ctrl-shift-1");
    }

    // What needs the screen says so. A terminal is there once its tab was on screen.
    for (action, args) in [("pane.paste", json!({})), ("client.find.open", json!({}))] {
        let why = ask(&mut test, action, args, Some(&hidden)).unwrap_err();
        assert!(why.contains("not on screen"), "{action}: {why}");
    }

    // Two tabs are picked, but only one is named.
    let (session, picked) = (test.session.clone(), test.tabs[1].clone());
    test.app.workspace(0, |workspace, _, cx| {
        workspace.click_tab(&session, &picked, gpui::Modifiers::control(), cx);
    });
    ask(&mut test, "client.tab.close", json!({}), Some(&hidden)).unwrap();
    let left = [0, 2, 3].map(|index| test.tabs[index].clone());
    let tabs = TestApp::server_tabs(&test.rex, &test.session).unwrap();
    assert_eq!((tabs, test.app.tab(0)), (left.to_vec(), Some(shown)));

    let why = ask(&mut test, "client.tab.close", json!({}), Some(&hidden)).unwrap_err();
    assert!(why.contains("no such pane"), "{why}");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_named_session_is_the_one_that_acts(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    test.app
        .change_settings(|settings| settings.confirm_close = ConfirmClose::Never);
    let (other, _) = session(&test.rex, 2);
    test.app.rest();
    let about = json!({"session_id": other});
    ask_about(&mut test, "pane.close", json!({}), about.clone()).unwrap();
    assert_eq!(TestApp::server_tabs(&test.rex, &other).unwrap().len(), 1);
    ask_about(&mut test, "client.tab.close", json!({}), about).unwrap();
    assert_eq!(TestApp::server_tabs(&test.rex, &other), None);
    assert_eq!(test.panes().0.len(), 1);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn only_the_user_answers_a_question(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 2, cx);
    test.app
        .change_settings(|settings| settings.confirm_close = ConfirmClose::Always);
    let none = json!({});
    ask(&mut test, "client.tab.close", none.clone(), None).unwrap();
    test.app.animate(0);
    let question = Some(Closing::Tabs(
        test.session.clone(),
        vec![test.tabs[0].clone()],
    ));
    for action in ["client.tab.close", "client.tab.next", "pane.close"] {
        let why = ask(&mut test, action, none.clone(), None).unwrap_err();
        assert!(why.contains("question"), "{action}: {why}");
        assert_eq!(test.app.asked(0), question, "{action}");
    }
    let tabs = |test: &mut Keyboard| TestApp::server_tabs(&test.rex, &test.session).unwrap();
    assert_eq!(tabs(&mut test).len(), 2);
    test.app.run(0, "client.tab.close");
    test.app.rest();
    assert_eq!(tabs(&mut test).len(), 1);
    ask(&mut test, "client.tab.new", none, None).unwrap();
    assert_eq!(tabs(&mut test).len(), 2);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn an_action_goes_on_with_the_pane_it_started_from(cx: &mut TestAppContext) {
    let init = r#"
        rex.action{ name = "ask", title = "Ask", run = function(ctx, args)
            local name = rex.ui.input({ title = "Name?" })
            rex.client.queue("pane.zoom")
        end }
        rex.bind("alt+q", "ask")
    "#;
    let mut test = Keyboard::start(init, 1, cx);
    test.press("alt-d");
    let started = test.panes().1;
    test.press("alt-q ctrl-alt-left");
    assert_ne!(test.panes().1, started);
    answer(&mut test, Answer::Text("a".into()));
    assert_eq!(tab(&mut test, 0).zoomed_block, Some(started.clone()));

    // Without its pane, it does nothing.
    test.press("alt-q");
    let closing = Closing::Panes(test.session.clone(), vec![started]);
    test.app
        .workspace(0, |workspace, _, cx| workspace.close(closing, cx));
    // The question has the keyboard, so not with a shortcut.
    ask(&mut test, "pane.split.right", json!({}), None).unwrap();
    answer(&mut test, Answer::Text("b".into()));
    let tab = tab(&mut test, 0);
    assert_eq!((tab.blocks().count(), tab.zoomed_block), (2, None));
}
