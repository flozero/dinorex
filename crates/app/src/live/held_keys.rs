//! A key held while the focus goes from a terminal to a field or a question, and back.

use super::keys::Keyboard;
use super::*;
use dinorex_ui::CALM;
use dinorex_ui::picker::Page;
use gpui::{KeyDownEvent, KeyUpEvent, Keystroke, PlatformInput, RawKey};

const ENTER: (&str, u32) = ("enter", 28);
const BACKSPACE: (&str, u32) = ("backspace", 14);
const X: (&str, u32) = ("x", 45);
const NEXT_PANE: (&str, u32) = ("alt-]", 27);

#[derive(Clone, Copy)]
enum Move {
    Down,
    Repeat,
    Up,
}

/// As the keyboard says it. Returns whether the last event would write in a field.
fn key(test: &mut Keyboard, (name, code): (&'static str, u32), moves: &[Move]) -> bool {
    let mut keystroke = Keystroke::parse(name).unwrap();
    keystroke.key_char = (name == "x").then(|| name.to_owned());
    let mut writes = false;
    let down = |is_held| {
        PlatformInput::KeyDown(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held,
            prefer_character_input: false,
        })
    };
    for step in moves {
        let event = match step {
            Move::Down => down(false),
            Move::Repeat => down(true),
            Move::Up => PlatformInput::KeyUp(KeyUpEvent {
                keystroke: keystroke.clone(),
            }),
        };
        let raw = RawKey {
            code,
            pressed: !matches!(step, Move::Up),
            unshifted: name.chars().next_back().filter(|_| name != "enter"),
            consumed: gpui::Modifiers::default(),
            num_lock: false,
        };
        let window = test.app.windows[0];
        let send = |_, window: &mut Window, cx: &mut gpui::App| {
            window.set_modifiers(keystroke.modifiers);
            gpui::set_raw_key(Some(raw));
            let result = window.dispatch_event(event, cx);
            gpui::set_raw_key(None);
            result.propagate
        };
        writes = window.update(test.app.cx, send).unwrap();
        test.app.cx.run_until_parked();
    }
    test.app.rest();
    writes
}

fn rename_tab(test: &mut Keyboard) {
    test.app.run(0, "client.tab.rename");
    assert!(is_renaming(test));
}

/// Presses Enter, and keeps it down for what opens.
fn enter_held(test: &mut Keyboard) {
    key(test, ENTER, &[Move::Down, Move::Repeat, Move::Repeat]);
}

fn page(test: &mut Keyboard) -> Option<Page> {
    test.app.workspace(0, |workspace, _, cx| {
        let (picker, _) = workspace.picker()?;
        Some(picker.read(cx).page().clone())
    })
}

fn is_renaming(test: &mut Keyboard) -> bool {
    test.app
        .workspace(0, |workspace, _, _| workspace.is_picking("rename"))
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_key_that_ends_a_field_does_nothing_more(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    test.press("alt-d");
    // A shortcut that repeats comes just before.
    key(&mut test, NEXT_PANE, &[Move::Down, Move::Repeat, Move::Up]);
    let focused = test.panes().1;
    rename_tab(&mut test);
    key(&mut test, ENTER, &[Move::Down, Move::Repeat]);
    assert!(!is_renaming(&mut test));
    assert_eq!((test.panes().1, test.text()), (focused, String::new()));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_key_held_in_a_terminal_does_not_write_in_a_field(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    key(&mut test, X, &[Move::Down, Move::Repeat]);
    assert_eq!(test.text(), "xx");
    rename_tab(&mut test);
    assert!(!key(&mut test, X, &[Move::Repeat]));
    assert_eq!(test.text(), "xx");
    assert!(key(&mut test, X, &[Move::Up, Move::Down, Move::Repeat]));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_key_held_since_before_a_question_does_not_answer_it(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 2, cx);
    test.app
        .change_settings(|settings| settings.confirm_close = ConfirmClose::Always);
    key(&mut test, ENTER, &[Move::Down]);
    test.app.run(0, "client.tab.close");
    test.app.animate(0);
    key(&mut test, ENTER, &[Move::Repeat]);
    assert!(test.app.asked(0).is_some());
    key(&mut test, ENTER, &[Move::Up, Move::Down, Move::Repeat]);
    assert!(test.app.asked(0).is_none());
    let tabs = TestApp::server_tabs(&test.rex, &test.session);
    assert_eq!(
        (tabs.unwrap(), test.text()),
        (vec![test.tabs[1].clone()], String::new())
    );
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_key_that_ends_a_search_does_not_leave_copy_mode(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    test.press("o n e enter ctrl-shift-m /");
    test.press("o n e");
    key(&mut test, ENTER, &[Move::Down, Move::Repeat]);
    let copying = |workspace: &mut Workspace, cx: &gpui::App| workspace.is_copying(cx);
    let copying = test
        .app
        .workspace(0, |workspace, _, cx| copying(workspace, cx));
    assert!(copying);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_key_held_since_before_a_page_does_nothing_in_it(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 2, cx);
    test.press("alt-d");
    test.rex
        .create_session(Some("other"), &cat())
        .wait()
        .unwrap();
    let pages = [
        ("client.palette.toggle", "commands"),
        ("session.switch", "sessions"),
        ("session.rename", "rename"),
        ("client.tab.rename", "rename"),
        ("pane.rename", "rename"),
        ("pane.go_to", "go-to"),
        ("pane.go_to_directory", "folder"),
        ("pane.insert_path", "insert-path"),
        ("pane.move_to_tab", "pane-to-tab"),
        ("dinorex.tab.move_to_session", "tab-to-session"),
        ("client.shortcuts.edit", "shortcuts"),
    ];
    for (action, id) in pages {
        for held in [ENTER, BACKSPACE, X] {
            // From the terminal.
            key(&mut test, held, &[Move::Down]);
            test.app.run(0, action);
            let before = page(&mut test).expect(action);
            assert_eq!(before.id, id, "{action}");
            key(&mut test, held, &[Move::Repeat, Move::Repeat]);
            assert_eq!(page(&mut test).unwrap().id, id, "{action} {held:?}");
            assert_eq!(page(&mut test).unwrap().text, before.text, "{action}");
            key(&mut test, held, &[Move::Up]);
            test.press("escape");
            assert!(page(&mut test).is_none(), "{action}");
        }
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn enter_held_in_the_palette_does_nothing_in_the_next_page(cx: &mut TestAppContext) {
    let init = r#"
        rex.action{ name = "one", title = "Ask one", run = function(ctx, args)
            local name = rex.ui.input({ title = "Name", value = "ada" })
            if name then rex.session.set_label{ label = name } end
        end }
        rex.action{ name = "two", title = "Ask two", run = function(ctx, args)
            local name = rex.ui.pick({ title = "Which", items = { "a", "b" } })
            if name then rex.session.set_label{ label = name } end
        end }"#;
    let mut test = Keyboard::start(init, 2, cx);
    let name = |test: &mut Keyboard| {
        let session = test.session.clone();
        test.app.state().session(&session).unwrap().label.clone()
    };
    let before = name(&mut test);
    test.rex
        .create_session(Some("other"), &cat())
        .wait()
        .unwrap();
    let titles = [
        "change session",
        "rename session",
        "rename tab",
        "go to anything",
        "go to directory",
        "insert path",
        "move tab to session",
        "go to tab",
        "ask one",
        "ask two",
    ];
    for title in titles {
        test.press("ctrl-shift-p");
        test.write(title);
        enter_held(&mut test);
        let shown = page(&mut test).expect(title).id;
        assert_ne!(shown, "commands", "{title}");
        key(&mut test, BACKSPACE, &[Move::Repeat]);
        key(&mut test, X, &[Move::Repeat]);
        assert_eq!(page(&mut test).expect(title).id, shown);
        key(&mut test, ENTER, &[Move::Up]);
        while page(&mut test).is_some() {
            test.press("escape");
        }
    }
    assert_eq!(
        (name(&mut test), test.text()),
        (before.clone(), String::new())
    );

    // The answer to a question goes no further either.
    test.press("ctrl-shift-p");
    test.write("ask one");
    test.press("enter");
    assert!(page(&mut test).is_some());
    test.app.rest_for(CALM);
    enter_held(&mut test);
    key(&mut test, ENTER, &[Move::Up]);
    assert_eq!(
        (name(&mut test), test.text()),
        ("ada".into(), String::new())
    );
    test.types_in_the_terminal("typed");
}
