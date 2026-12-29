//! Programs that ask to read the clipboard.

use super::*;
use gpui::ClipboardItem;

/// Runs a script that asks for the clipboard, says yes, and gives what the script has then written
/// in the file `answer`.
fn say_yes(script: &str, cx: &mut TestAppContext) -> (String, Option<String>) {
    let server = Server::start();
    let answer = server.folder.join("answer");
    let script = script.replace("ANSWER", &answer.display().to_string());
    let rex = TestApp::other(&server);
    let block = BlockSpec::command(&["sh", "-c", &format!("stty raw -echo; {script}")]);
    let session = rex.create_session(None, &block).wait().unwrap();
    let mut app = TestApp::open(&server.socket(), vec![showing(&session)], cx);
    app.cx
        .update(|cx| cx.write_to_clipboard(ClipboardItem::new_string("secret".into())));
    let window = app.windows[0];
    window
        .update(app.cx, |_, window, _| window.activate_window())
        .unwrap();
    app.rest();
    // The question comes one second after the start, and Enter counts a moment later.
    std::thread::sleep(Duration::from_millis(1000));
    app.rest();
    std::thread::sleep(Duration::from_millis(600));
    app.key(0, "enter");
    app.rest();
    let written = std::fs::read_to_string(&answer).unwrap_or_default();
    (written, app.notice(0))
}

const ASK: &str = r"sleep 1; printf '\033]52;c;?\007'";

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_program_that_asks_gets_the_clipboard(cx: &mut TestAppContext) {
    let (written, notice) = say_yes(&format!("{ASK}; exec cat > ANSWER"), cx);
    assert_eq!(written, "\x1b]52;c;c2VjcmV0\x1b\\");
    assert_eq!(notice, None);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn another_program_does_not_get_the_clipboard(cx: &mut TestAppContext) {
    // Each program of an interactive shell is in the foreground in its turn.
    let script = format!("set -m; sh -c \"{ASK}; sleep 0.3\"; cat > ANSWER");
    let (written, notice) = say_yes(&script, cx);
    assert_eq!(written, "");
    assert_eq!(notice.as_deref(), Some("Clipboard Not Shared"));
}
