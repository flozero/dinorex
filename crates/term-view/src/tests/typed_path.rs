use rex_client::KeyAction;

use super::*;

/// A terminal with this text, and what `path` in place of `started` sends to its program.
fn inserted(side: &Side, started: &str, path: &str, cx: &mut VisualTestContext) -> Vec<String> {
    side.inputs.try_iter().count();
    cx.update(|window, cx| {
        let view = side.view.clone();
        view.update(cx, |view, cx| view.insert_path(started, path, window, cx));
    });
    rest(cx);
    let inputs = side.inputs.try_iter();
    let sent = inputs.filter_map(|input| match input {
        Input::Key(key) if key.action == KeyAction::Press => Some(key.key.into_owned()),
        Input::Paste(text) => Some(text),
        _ => None,
    });
    sent.collect()
}

fn started(side: &Side, cx: &mut VisualTestContext) -> String {
    side.view.read_with(cx, |view, _| view.started_path())
}

#[gpui::test]
fn a_started_path_is_completed_or_replaced(cx: &mut TestAppContext) {
    let ([side, _], cx) = open(["$ cat src/m", ""], cx);
    assert_eq!(started(&side, cx), "src/m");
    assert_eq!(inserted(&side, "src/m", "src/main.rs", cx), ["ain.rs"]);
    let replaced = inserted(&side, "src/m", "x y", cx);
    assert_eq!(replaced[..5], ["backspace"; 5]);
    assert_eq!(replaced[5..], ["'x y'"]);
}

#[gpui::test]
fn what_is_not_the_started_path_any_more_stays(cx: &mut TestAppContext) {
    let ([side, _], cx) = open(["$ cat src/m", ""], cx);
    side.write("\r\n$ other");
    side.wait(cx, |view| {
        view.frame.lines.len() > 1 && view.started_path().is_empty()
    });
    assert_eq!(inserted(&side, "src/m", "x", cx), ["x"]);
}

/// The cursor of copy mode is not the one of the program.
#[gpui::test]
fn copy_mode_has_no_started_path(cx: &mut TestAppContext) {
    let ([side, _], cx) = open(["old/path\r\n$ ", ""], cx);
    side.view.update(cx, |view, cx| view.enter_copy_mode(cx));
    side.wait(cx, |view| view.frame.copying.is_some());
    cx.simulate_keystrokes("k $");
    side.wait(cx, |view| view.frame.copying.unwrap().column == 8);
    assert_eq!(started(&side, cx), "");
    assert_eq!(inserted(&side, "", "/tmp", cx), ["/tmp"]);
    assert!(side.view.read_with(cx, |view, _| !view.is_copying()));
}

#[gpui::test]
fn a_path_that_could_run_something_is_asked_about(cx: &mut TestAppContext) {
    let ([side, _], cx) = open(["$ ", ""], cx);
    assert!(inserted(&side, "", "a\nrm b", cx).is_empty());
    assert!(side.view.read_with(cx, |view, _| view.is_asking()));
}
