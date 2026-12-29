//! What `rex do` and `init.lua` ask the app.

use super::keys::Keyboard;
use super::*;
use crate::prompts::{self, Answer};
use rex_client::{Error, PromptKind};
use serde_json::{Value, json};

/// Asks as `rex do` does, while the app works.
fn ask(
    test: &mut Keyboard,
    action: &str,
    args: Value,
    block: Option<&BlockId>,
) -> Result<(), String> {
    let core = test.app.core.clone();
    let server = core.read_with(test.app.cx, |core, _| core.state().server.clone());
    let mut payload = json!({
        "client_id": server.unwrap().client_id, "action": action, "args": args,
    });
    if let Some(block) = block {
        payload["session_id"] = json!(test.session);
        payload["block_id"] = json!(block);
    }
    let reply = test.rex.call("client.perform", payload);
    let waiting = std::thread::spawn(move || reply.wait());
    test.app.rest();
    match waiting.join().unwrap() {
        Ok(_) => Ok(()),
        Err(Error::Server { message, .. }) => Err(message),
        Err(error) => panic!("{error}"),
    }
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
fn the_questions_of_init_lua_wait_for_an_answer(cx: &mut TestAppContext) {
    let init = r#"
        rex.action{ name = "ask", title = "Ask", run = function(ctx, args)
            local name = rex.ui.input({ title = "Name?" })
            if name then rex.client.queue("pane.split", { direction = "right" }) end
        end }
        rex.bind("alt+q", "ask")
    "#;
    let mut test = Keyboard::start(init, 1, cx);
    let open = |test: &mut Keyboard| {
        test.app
            .cx
            .update(|cx| prompts::shared(cx).read(cx).open().to_vec())
    };
    let answer = |test: &mut Keyboard, answer: Answer| {
        let call_id = open(test)[0].call_id.clone();
        test.app.cx.update(|cx| {
            let prompts = prompts::shared(cx).clone();
            prompts.update(cx, |prompts, cx| {
                prompts.answer(&call_id, answer, cx).detach();
            });
        });
        test.app.rest();
        assert_eq!(open(test), []);
    };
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
