//! Search, prompts and copy mode, on what a real server sends.

use dinorex_term::{Motion, ScrollTo, Toward};

use crate::{run, text};

/// Three commands of a shell that marks its prompts, with the numbers up to 40 each.
const COMMANDS: &str = r"
for command in 1 2 3; do
  printf '\033]133;A\007$ \033]133;B\007count %s\033]133;C\007\n' $command
  seq 40
done
printf '\033]133;A\007$ \033]133;B\007ready'
read line
seq 1000 2000
echo finished
sleep 100";

#[test]
#[ignore = "needs a rex server"]
fn finds_in_what_came_before_the_terminal_was_opened() {
    let mut setup = run(COMMANDS);
    setup.wait_text("ready");
    setup.open_again();
    setup.wait_text("ready");
    setup.terminal.search("count");
    let found = setup.wait("the matches", |frame| frame.found.is_some());
    let found = found.found.unwrap();
    assert_eq!((found.total, found.current), (3, Some(1)));
    setup.terminal.go_to_match(Toward::Newer);
    let frame = setup.wait("the oldest match", |frame| {
        frame.found.as_ref().unwrap().current == Some(3)
    });
    assert!(text(&frame).contains("count 1"));
}

#[test]
#[ignore = "needs a rex server"]
fn the_marks_of_prompts_come_with_the_snapshot() {
    let mut setup = run(COMMANDS);
    setup.wait_text("ready");
    setup.open_again();
    setup.wait_text("ready");
    let first = |frame: &dinorex_term::Frame| frame.lines[0].row.text.clone();
    setup.terminal.jump_to_prompt(Toward::Older);
    setup.wait("the last command", |frame| first(frame) == "$ count 3");
    setup.terminal.scroll(ScrollTo::Top);
    setup.wait("the top", |frame| first(frame) == "$ count 1");
    setup.terminal.jump_to_prompt(Toward::Newer);
    setup.wait("the next command", |frame| first(frame) == "$ count 2");
}

#[test]
#[ignore = "needs a rex server"]
fn copy_mode_stands_still_while_the_program_writes() {
    let setup = run(COMMANDS);
    setup.wait_text("ready");
    setup.terminal.enter_copy_mode();
    setup.wait("copy mode", |frame| frame.copying.is_some());
    // Straight to the program: copy mode has the keys.
    let enter = rex_client::Input::Text("\r".into());
    let sent = setup.client.rex.input(&setup.session, &setup.block, &enter);
    sent.unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    setup.terminal.copy_go(Motion::LineStart, None, false);
    let frame = setup.wait("the start of the line", |frame| {
        frame.copying.unwrap().column == 1
    });
    assert!(text(&frame).contains("ready"));
    setup.terminal.leave_copy_mode();
    setup.wait_text("finished");
}
