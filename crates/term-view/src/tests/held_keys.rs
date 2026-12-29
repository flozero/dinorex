//! A key held down goes on where it was pressed, and nowhere else.

use gpui::{KeyDownEvent, Keystroke, RawKey};
use rex_client::KeyAction;

use super::*;

const ENTER: (&str, u32) = ("enter", 28);
const D: (&str, u32) = ("ctrl-d", 32);

/// The key goes down, or repeats.
fn press((key, code): (&'static str, u32), is_held: bool, cx: &mut VisualTestContext) {
    gpui::set_raw_key(Some(RawKey {
        code,
        pressed: true,
        unshifted: None,
        consumed: Modifiers::none(),
        num_lock: false,
    }));
    cx.simulate_event(KeyDownEvent {
        keystroke: Keystroke::parse(key).unwrap(),
        is_held,
        prefer_character_input: false,
    });
    gpui::set_raw_key(None);
}

fn keys(side: &Side) -> Vec<KeyAction> {
    let keys = side.inputs.try_iter().filter_map(|input| match input {
        Input::Key(key) => Some(key.action),
        _ => None,
    });
    keys.collect()
}

#[gpui::test]
fn a_held_key_does_not_go_to_the_next_terminal(cx: &mut TestAppContext) {
    let ([one, two], cx) = open(["", ""], cx);
    press(D, false, cx);
    press(D, true, cx);
    assert_eq!(keys(&one), [KeyAction::Press, KeyAction::Repeat]);
    // As when the program ends and its pane closes.
    cx.update(|window, cx| two.view.update(cx, |view, cx| view.focus(window, cx)));
    press(D, true, cx);
    assert_eq!((keys(&one), keys(&two)), (vec![], vec![]));
    press(D, false, cx);
    press(D, true, cx);
    assert_eq!(keys(&two), [KeyAction::Press, KeyAction::Repeat]);
}

#[gpui::test]
fn the_key_that_answers_does_not_go_to_the_program(cx: &mut TestAppContext) {
    let ([side, _], cx) = open(["", ""], cx);
    let risky = |view: &mut TerminalView, cx: &mut Context<TerminalView>| {
        view.drop_item(ClipboardItem::new_string("rm x\n".into()), None, cx);
    };
    side.view.update(cx, risky);
    rest(cx);
    side.inputs.try_iter().for_each(drop);
    calm();
    press(ENTER, false, cx);
    press(ENTER, true, cx);
    let sent: Vec<_> = side.inputs.try_iter().collect();
    assert_eq!(sent, [Input::Paste("rm x\n".into())]);
}

#[gpui::test]
fn a_key_held_since_before_a_question_does_not_answer_it(cx: &mut TestAppContext) {
    let ([side, _], cx) = open(["", ""], cx);
    press(("escape", 1), false, cx);
    side.view.update(cx, |view, cx| {
        view.drop_item(ClipboardItem::new_string("rm x\n".into()), None, cx);
    });
    rest(cx);
    press(("escape", 1), true, cx);
    assert!(is_asked(&side, cx));
}

#[gpui::test]
fn the_key_that_leaves_copy_mode_does_not_go_to_the_program(cx: &mut TestAppContext) {
    let ([side, _], cx) = open(["one", ""], cx);
    side.view.update(cx, |view, cx| view.enter_copy_mode(cx));
    side.wait(cx, |view| view.frame.copying.is_some());
    side.inputs.try_iter().for_each(drop);
    press(ENTER, false, cx);
    assert!(!side.view.read_with(cx, |view, _| view.is_copying()));
    press(ENTER, true, cx);
    assert_eq!(keys(&side), []);
}
