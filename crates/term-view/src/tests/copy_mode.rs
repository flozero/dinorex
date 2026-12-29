use dinorex_term::Selecting;

use super::*;
use crate::{CopyModeAction, Motion};

/// Copy mode in the first terminal, with this text.
fn copying<'a>(text: &str, cx: &'a mut TestAppContext) -> (Side, &'a mut VisualTestContext) {
    let ([side, _], cx) = open([text, ""], cx);
    side.inputs.try_iter().count();
    side.view.update(cx, |view, cx| view.enter_copy_mode(cx));
    side.wait(cx, |view| view.frame.copying.is_some());
    (side, cx)
}

fn place(view: &TerminalView) -> Option<(u32, u16)> {
    let copying = view.frame.copying?;
    Some((copying.line, copying.column))
}

fn copied(cx: &mut VisualTestContext) -> Option<String> {
    cx.read_from_clipboard().and_then(|item| item.text())
}

#[gpui::test]
fn keys_move_and_nothing_goes_to_the_program(cx: &mut TestAppContext) {
    let (side, cx) = copying("one two three\r\nfour five", cx);
    cx.simulate_keystrokes("g");
    side.wait(cx, |view| place(view) == Some((1, 1)));
    cx.simulate_keystrokes("2 w");
    side.wait(cx, |view| place(view) == Some((1, 9)));
    cx.simulate_keystrokes("0");
    side.wait(cx, |view| place(view) == Some((1, 1)));
    cx.simulate_keystrokes("f t");
    side.wait(cx, |view| place(view) == Some((1, 5)));
    cx.simulate_keystrokes(";");
    side.wait(cx, |view| place(view) == Some((1, 9)));
    cx.simulate_keystrokes(",");
    side.wait(cx, |view| place(view) == Some((1, 5)));
    // Escape gives up what waits for a character, then leaves.
    cx.simulate_keystrokes("f escape w");
    side.wait(cx, |view| place(view) == Some((1, 9)));
    cx.simulate_keystrokes("escape");
    side.wait(cx, |view| view.frame.copying.is_none());
    assert_eq!(side.inputs.try_iter().count(), 0);
    cx.simulate_input("x");
    assert_eq!(side.inputs.try_iter().count(), 1);
}

#[gpui::test]
fn a_yank_copies_and_leaves(cx: &mut TestAppContext) {
    let (side, cx) = copying("one two three", cx);
    cx.simulate_keystrokes("g v e y");
    assert!(side.view.read_with(cx, |view, _| !view.is_copying()));
    // The copy is still on screen, until a key or the end of the flash.
    side.wait(cx, |view| view.copied.is_some() && view.frame.has_selection);
    assert_eq!(copied(cx).as_deref(), Some("one"));
    cx.simulate_input("x");
    side.wait(cx, |view| view.frame.copying.is_none());
}

#[gpui::test]
fn the_next_key_does_not_stop_a_copy(cx: &mut TestAppContext) {
    let (side, cx) = copying("one two three", cx);
    cx.simulate_keystrokes("g v e");
    side.wait(cx, |view| place(view) == Some((1, 3)));
    // The key comes before the text, as with a large copy.
    cx.update(|window, cx| {
        side.view.update(cx, |view, cx| {
            view.yank(window, cx);
            view.type_input(text("x"), cx);
        });
    });
    side.wait(cx, |view| view.frame.copying.is_none());
    rest(cx);
    assert_eq!(copied(cx).as_deref(), Some("one"));
    assert!(
        side.view
            .read_with(cx, |view, _| view.leaving_copy_mode.is_none())
    );
}

#[gpui::test]
fn copies_to_the_end_of_the_line(cx: &mut TestAppContext) {
    let (side, cx) = copying("one two three", cx);
    cx.simulate_keystrokes("g w shift-d");
    side.wait(cx, |view| view.copied.is_some());
    assert_eq!(copied(cx).as_deref(), Some("two three"));
    cx.executor().advance_clock(Duration::from_secs(1));
    side.wait(cx, |view| view.frame.copying.is_none());
}

#[gpui::test]
fn searches_from_the_cursor(cx: &mut TestAppContext) {
    let (side, cx) = copying("x one\r\ny one\r\nz one\r\nend", cx);
    cx.simulate_keystrokes("g /");
    cx.simulate_input("one");
    side.wait(cx, |view| view.frame.found.is_some());
    // The cursor waits for Enter.
    assert_eq!(side.view.read_with(cx, |view, _| place(view)), Some((1, 1)));
    cx.simulate_keystrokes("enter");
    side.wait(cx, |view| place(view) == Some((1, 3)));
    cx.simulate_keystrokes("n");
    side.wait(cx, |view| place(view) == Some((2, 3)));
    cx.simulate_keystrokes("shift-n");
    side.wait(cx, |view| place(view) == Some((1, 3)));
    cx.simulate_keystrokes("q");
    side.wait(cx, |view| view.frame.found.is_none());
    assert!(side.view.read_with(cx, |view, _| !view.is_finding()));
}

#[gpui::test]
fn shift_and_a_page_selects_instead_of_scrolling(cx: &mut TestAppContext) {
    let (side, cx) = copying("one\r\ntwo\r\nthree", cx);
    cx.simulate_keystrokes("shift-pageup");
    side.wait(cx, |view| place(view) == Some((1, 3)));
    let selecting = side
        .view
        .read_with(cx, |view, _| view.frame.copying.unwrap().selecting);
    assert_eq!(selecting, Some(Selecting::Characters));
}

#[gpui::test]
fn an_input_method_types_signs(cx: &mut TestAppContext) {
    let (side, cx) = copying("  one two", cx);
    cx.update(|window, cx| {
        side.view.update(cx, |view, cx| {
            gpui::EntityInputHandler::replace_text_in_range(view, None, "^", window, cx);
        });
    });
    side.wait(cx, |view| place(view) == Some((1, 3)));
    assert_eq!(side.inputs.try_iter().count(), 0);
}

#[gpui::test]
fn the_app_can_do_what_the_keys_do(cx: &mut TestAppContext) {
    let (side, cx) = copying("one\r\ntwo", cx);
    let act = |action, cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            let view = side.view.clone();
            view.update(cx, |view, cx| view.copy_mode_action(action, window, cx));
        });
    };
    act(CopyModeAction::Move(Motion::HistoryTop), cx);
    side.wait(cx, |view| place(view) == Some((1, 1)));
    act(CopyModeAction::Leave, cx);
    side.wait(cx, |view| view.frame.copying.is_none());
}
