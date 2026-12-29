use dinorex_term::ScrollTo;
use rex_client::StreamSize;

use super::*;

/// The numbers up to 100, each on its line.
fn numbers() -> String {
    let mut text = String::new();
    for number in 1..100 {
        text += &format!("{number}\r\n");
    }
    text + "100"
}

fn found(view: &TerminalView) -> Option<(usize, usize)> {
    let found = view.frame.found.as_ref()?;
    Some((found.current?, found.total))
}

fn find(side: &Side, cx: &mut VisualTestContext) {
    let view = side.view.clone();
    cx.update(|window, cx| view.update(cx, |view, cx| view.find(window, cx)));
    cx.run_until_parked();
}

fn has_focus(side: &Side, cx: &mut VisualTestContext) -> bool {
    let view = side.view.clone();
    cx.update(|window, cx| view.read(cx).focus.is_focused(window))
}

#[gpui::test]
fn finds_what_is_typed_and_gives_the_keyboard_back(cx: &mut TestAppContext) {
    let ([side, _], cx) = open([&numbers(), ""], cx);
    find(&side, cx);
    assert!(!has_focus(&side, cx));
    let view = side.view.clone();
    assert!(cx.update(|window, cx| view.read(cx).has_focus(window, cx)));
    cx.simulate_input("7");
    side.wait(cx, |view| found(view) == Some((1, 20)));
    cx.simulate_keystrokes("enter");
    side.wait(cx, |view| found(view) == Some((2, 20)));
    cx.simulate_keystrokes("shift-enter");
    side.wait(cx, |view| found(view) == Some((1, 20)));
    cx.simulate_keystrokes("shift-enter");
    side.wait(cx, |view| found(view) == Some((20, 20)));
    side.wait(cx, |view| view.frame.scroll.top == 0.0);

    cx.simulate_keystrokes("escape");
    side.wait(cx, |view| view.frame.found.is_none());
    assert!(has_focus(&side, cx));
    // Nothing of it was for the program.
    let typed = side
        .inputs
        .try_iter()
        .filter(|input| matches!(input, Input::Text(_) | Input::Key(_)));
    assert_eq!(typed.count(), 0);
}

#[gpui::test]
fn the_next_bar_has_the_last_search(cx: &mut TestAppContext) {
    let ([left, right], cx) = open([&numbers(), "42 and 7"], cx);
    find(&left, cx);
    cx.simulate_input("42");
    left.wait(cx, |view| found(view) == Some((1, 1)));
    cx.simulate_keystrokes("escape");
    find(&right, cx);
    right.wait(cx, |view| found(view) == Some((1, 1)));
    // Its text is selected: typing replaces it.
    cx.simulate_input("7");
    right.wait(cx, |view| {
        let found = view.frame.found.as_ref();
        found.is_some_and(|found| &*found.text == "7")
    });
}

#[gpui::test]
fn opens_with_the_selection(cx: &mut TestAppContext) {
    let ([side, _], cx) = open(["one two one\r\none", ""], cx);
    let (from, to) = (side.cell(4.1, 0.5, cx), side.cell(6.9, 0.5, cx));
    cx.simulate_mouse_down(from, LEFT, Modifiers::none());
    cx.simulate_mouse_move(to, LEFT, Modifiers::none());
    cx.simulate_mouse_up(to, LEFT, Modifiers::none());
    side.wait(cx, |view| view.has_selection());
    find(&side, cx);
    side.wait(cx, |view| {
        let found = view.frame.found.as_ref();
        found.is_some_and(|found| &*found.text == "two")
    });
}

#[gpui::test]
fn next_opens_the_bar_when_there_is_none(cx: &mut TestAppContext) {
    let ([side, _], cx) = open([&numbers(), ""], cx);
    find(&side, cx);
    cx.simulate_input("9");
    side.wait(cx, |view| found(view) == Some((1, 20)));
    cx.simulate_keystrokes("escape");
    side.wait(cx, |view| view.frame.found.is_none());
    let next = |cx: &mut VisualTestContext| {
        let view = side.view.clone();
        cx.update(|window, cx| view.update(cx, |view, cx| view.find_next(window, cx)));
    };
    next(cx);
    side.wait(cx, |view| found(view) == Some((1, 20)));
    next(cx);
    side.wait(cx, |view| found(view) == Some((2, 20)));
}

#[gpui::test]
fn a_program_can_be_searched_while_it_has_the_mouse(cx: &mut TestAppContext) {
    let text = format!("\x1b[?1049h{MOUSE_ON}\x1b[Hred green red");
    let ([side, _], cx) = open([&text, ""], cx);
    find(&side, cx);
    cx.simulate_input("red");
    side.wait(cx, |view| found(view) == Some((1, 2)));
}

#[gpui::test]
fn the_bar_leaves_the_match_it_would_cover(cx: &mut TestAppContext) {
    // One in the last row, and one in the first row where the bar is.
    let ([side, _], cx) = open(["", ""], cx);
    let grid = side.view.read_with(cx, |view, _| view.grid.unwrap());
    side.send(TerminalOutput::Resize(StreamSize {
        cols: grid.columns,
        rows: grid.rows,
        cell_width_px: 10,
        cell_height_px: 20,
        owner: None,
    }));
    side.write(&format!("\x1b[1;{}Hword", grid.columns - 10));
    side.write(&format!("\x1b[{};1Hword", grid.rows));
    find(&side, cx);
    let rest = side.view.read_with(cx, |view, _| view.find_bar_top());
    cx.simulate_input("word");
    side.wait(cx, |view| found(view) == Some((1, 2)));
    assert_eq!(side.view.read_with(cx, |view, _| view.find_bar_top()), rest);
    cx.simulate_keystrokes("enter");
    side.wait(cx, |view| found(view) == Some((2, 2)));
    let (top, row) = side.view.read_with(cx, |view, _| {
        (view.find_bar_top(), view.grid.unwrap().row_height())
    });
    assert!(top > row, "{top} is under the first row");
}

#[gpui::test]
fn prompts_are_jumped_to(cx: &mut TestAppContext) {
    let mut text = String::new();
    for _ in 0..3 {
        text += "\x1b]133;A\x07$ \x1b]133;C\x07\r\n";
        text += &"output\r\n".repeat(30);
    }
    let ([side, _], cx) = open([&text, ""], cx);
    let jump = |cx: &mut VisualTestContext, up: bool| {
        side.view.update(cx, |view, cx| match up {
            true => view.previous_prompt(cx),
            false => view.next_prompt(cx),
        });
    };
    jump(cx, true);
    side.wait(cx, |view| view.frame.scroll.top == 62.0);
    jump(cx, true);
    side.wait(cx, |view| view.frame.scroll.top == 31.0);
    jump(cx, false);
    side.wait(cx, |view| view.frame.scroll.top == 62.0);
    side.view
        .update(cx, |view, cx| view.scroll_to(ScrollTo::Top, cx));
    side.wait(cx, |view| view.frame.scroll.top == 0.0);
}
