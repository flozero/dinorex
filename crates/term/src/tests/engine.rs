use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use rex_client::{Input, Key, Mods, MouseButton, TerminalOutput};
use tokio::sync::mpsc::Sender;

use super::*;
use crate::*;

struct Setup {
    terminal: Terminal,
    output: Sender<TerminalOutput>,
    inputs: Receiver<Input>,
}

/// A terminal on a thread, that starts with this output.
fn start(output: &str) -> Setup {
    let (sender, receiver) = tokio::sync::mpsc::channel(64);
    let (input, inputs) = channel();
    let send = move |sent: &Input| input.send(sent.clone()).unwrap();
    let setup = Setup {
        terminal: Terminal::start(receiver, send, CursorDefaults::default()),
        output: sender,
        inputs,
    };
    let snapshot = screen(output).snapshot().unwrap();
    setup.send(TerminalOutput::Snapshot(snapshot.into()));
    setup.wait(|frame| frame.status == Status::Live);
    setup
}

impl Setup {
    fn send(&self, output: TerminalOutput) {
        self.output.blocking_send(output).unwrap();
    }

    fn write(&self, text: &str) {
        self.send(TerminalOutput::Bytes(text.as_bytes().to_vec().into()));
    }

    #[track_caller]
    fn wait(&self, done: impl Fn(&Frame) -> bool) -> Frame {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            let frame = self.terminal.frame();
            if done(&frame) {
                return Frame::clone(&frame);
            }
            assert!(
                Instant::now() < end,
                "{:?} {:?}",
                frame.status,
                texts(&frame)
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

fn answer<T>(future: impl Future<Output = T>) -> T {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build();
    runtime.unwrap().block_on(future)
}

#[test]
fn output_and_sizes_are_applied_in_order() {
    let setup = start("");
    setup.write("abcdefghij");
    setup.send(TerminalOutput::Resize(size(5, 5)));
    setup.write("x");
    let frame = setup.wait(|frame| texts(frame).contains(&"x"));
    assert_eq!(texts(&frame), ["abcde", "fghij", "x", "", ""]);
    assert_eq!(frame.status, Status::Live);
}

#[test]
fn the_status_follows_the_stream() {
    let setup = start("text");
    setup.send(TerminalOutput::Reconnecting);
    let frame = setup.wait(|frame| frame.status == Status::Reconnecting);
    assert_eq!(texts(&frame)[0], "text");
    setup.send(TerminalOutput::Resumed);
    setup.wait(|frame| frame.status == Status::Live);
    setup.send(TerminalOutput::Exited { code: 3 });
    let frame = setup.wait(|frame| frame.status == Status::Exited(3));
    assert_eq!((texts(&frame)[0], frame.cursor), ("text", None));
    setup.send(TerminalOutput::Ended(None));
    setup.wait(|frame| frame.status == Status::Ended(None));
}

#[test]
fn a_broken_snapshot_is_an_error_not_a_crash() {
    let setup = start("");
    setup.send(TerminalOutput::Snapshot(b"GHOSTSNP nonsense"[..].into()));
    setup.wait(|frame| matches!(&frame.status, Status::Ended(Some(_))));
}

#[test]
fn typing_goes_out_and_brings_the_view_back() {
    let setup = start(&count(1, 30));
    setup.terminal.scroll(ScrollTo::Top);
    setup.wait(|frame| texts(frame).first() == Some(&"1"));
    let key = Input::Key(Key::press("key_a"));
    setup.terminal.input(&key);
    assert_eq!(setup.inputs.recv().unwrap(), key);
    setup.wait(|frame| frame.scroll.at_bottom());
}

#[test]
fn a_drag_selects_and_scrolls_by_itself() {
    let mut setup = start(&count(1, 30));
    let none = Mods::default();
    let at = |x, y| Position { x, y };
    let terminal = &mut setup.terminal;
    assert!(terminal.mouse_down(MouseButton::Left, at(1.9, 4.5), none));
    terminal.mouse_move(at(0.1, -3.0), none);
    setup.wait(|frame| frame.scroll.top == 0.0);
    setup
        .terminal
        .mouse_up(MouseButton::Left, at(0.1, -3.0), none);
    let text = answer(setup.terminal.selected_text()).unwrap();
    assert!(
        text.starts_with("1\n2\n") && text.ends_with("\n30"),
        "{text}"
    );
}

#[test]
fn a_program_with_the_mouse_gets_it_and_clears_the_selection() {
    let mut setup = start("text\x1b[?1000h");
    setup.terminal.select_all();
    setup.wait(|frame| frame.has_selection);
    let at = Position { x: 1.5, y: 0.5 };
    setup
        .terminal
        .mouse_down(MouseButton::Right, at, Mods::default());
    assert!(matches!(setup.inputs.recv().unwrap(), Input::Mouse(_)));
    setup.wait(|frame| !frame.has_selection);
}

#[test]
fn a_program_that_never_finishes_a_frame_is_shown() {
    let setup = start("before");
    let start = Instant::now();
    setup.write("\x1b[?2026h\r\x1b[2Kafter");
    setup.wait(|frame| texts(frame)[0] == "after");
    assert!(start.elapsed() > Duration::from_millis(900));
}

#[test]
fn nobody_looks_so_nothing_is_drawn() {
    let setup = start("");
    let mut frames = setup.terminal.frames();
    let mut told = 0;
    for number in 0..40 {
        setup.write(&format!("{number}\r\n"));
        std::thread::sleep(Duration::from_millis(6));
        let is_told = answer(async {
            tokio::time::timeout(Duration::ZERO, frames.changed())
                .await
                .is_ok()
        });
        told += u32::from(is_told);
    }
    assert!(told < 12, "{told} frames");
    // One look is enough to go on.
    setup.wait(|frame| texts(frame).contains(&"39"));

    setup.terminal.set_visible(false);
    setup.write("hidden");
    std::thread::sleep(Duration::from_millis(50));
    assert!(!texts(&setup.terminal.frame()).contains(&"hidden"));
    setup.terminal.set_visible(true);
    setup.wait(|frame| texts(frame).contains(&"hidden"));
}

#[test]
fn a_search_goes_on_during_output() {
    let setup = start(&count(1, 100));
    setup.terminal.search("7");
    let found = |frame: &Frame| {
        frame
            .found
            .as_ref()
            .map(|found| (found.total, found.current))
    };
    setup.wait(|frame| found(frame) == Some((20, Some(1))));
    setup.terminal.go_to_match(Toward::Older);
    let frame = setup.wait(|frame| found(frame) == Some((20, Some(2))));
    assert_eq!(texts(&frame)[2], "87");
    setup.write("\r\n7");
    let frame = setup.wait(|frame| found(frame) == Some((21, Some(3))));
    assert_eq!(texts(&frame)[2], "87");
    setup.terminal.search("");
    setup.wait(|frame| frame.found.is_none());
}

#[test]
fn copy_mode_stands_still_during_output() {
    let setup = start(&format!("{}\r\nlast word", count(1, 30)));
    let copying = |frame: &Frame| frame.copying.map(|copying| (copying.line, copying.column));
    setup.terminal.enter_copy_mode();
    setup.terminal.copy_go(Motion::WordBackward, None, false);
    setup.write("\r\nmore\x1b[2J\x1b[H\x1b[3Jother");
    let frame = setup.wait(|frame| copying(frame) == Some((31, 6)));
    assert_eq!(texts(&frame)[4], "last word");
    // The size changes both.
    setup.send(TerminalOutput::Resize(size(30, 4)));
    setup.wait(|frame| frame.columns == 30 && copying(frame) == Some((31, 6)));
    setup.terminal.copy_select(Selecting::Characters);
    setup.terminal.copy_go(Motion::LineEnd, None, false);
    let text = setup.terminal.selected_text();
    setup.terminal.leave_copy_mode();
    assert_eq!(answer(text).as_deref(), Some("word"));
    let frame = setup.wait(|frame| frame.copying.is_none());
    assert_eq!((texts(&frame)[0], frame.columns), ("other", 30));
    assert!(!frame.has_selection);
}

#[test]
fn copy_mode_waits_for_the_end_of_a_frame() {
    let setup = start("");
    setup.write("one\x1b[?2026h\x1b[Hhalf");
    setup.wait(|frame| texts(frame).first() == Some(&"one"));
    setup.terminal.enter_copy_mode();
    setup.terminal.copy_go(Motion::LineEnd, None, false);
    setup.write(" full\x1b[?2026l");
    let frame = setup.wait(|frame| frame.copying.is_some());
    assert_eq!(texts(&frame)[0], "half full");
}

#[test]
fn copy_mode_starts_even_if_a_frame_never_ends() {
    let setup = start("text\x1b[?2026h");
    setup.terminal.enter_copy_mode();
    let frame = setup.wait(|frame| frame.copying.is_some());
    assert_eq!(texts(&frame)[0], "text");
}

#[test]
fn the_mouse_moves_the_cursor_of_copy_mode() {
    let mut setup = start(&format!("{}\x1b[?1003h", count(100, 130)));
    setup.terminal.enter_copy_mode();
    setup.wait(|frame| frame.copying.is_some());
    let at = |x: f64, y: f64| Position { x, y };
    setup
        .terminal
        .mouse_down(MouseButton::Left, at(1.5, 1.5), Mods::default());
    let frame = setup.wait(|frame| frame.copying.is_some_and(|copying| copying.line == 28));
    assert_eq!(frame.copying.unwrap().column, 2);
    setup.terminal.mouse_move(at(3.0, 2.5), Mods::default());
    setup
        .terminal
        .mouse_up(MouseButton::Left, at(3.0, 2.5), Mods::default());
    let frame = setup.wait(|frame| frame.has_selection);
    let copying = frame.copying.unwrap();
    assert_eq!(
        (copying.line, copying.selecting),
        (29, Some(Selecting::Characters))
    );
    setup.terminal.copy_go(Motion::Down, None, false);
    let frame = setup.wait(|frame| frame.copying.unwrap().line == 30);
    assert!(frame.has_selection);
    // Nothing went to the program, that wants the mouse.
    assert!(setup.inputs.try_recv().is_err());
    setup
        .terminal
        .wheel(0.0, -2.5, at(1.0, 1.0), Mods::default());
    setup.wait(|frame| frame.scroll.top == 23.5);
}
