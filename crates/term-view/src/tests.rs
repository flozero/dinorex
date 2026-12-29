//! Two terminals side by side in a window that nobody sees, with what they send to programs.

mod copy_mode;
mod find;
mod held_keys;
mod permissions;
mod system_fonts;
mod typed_path;
mod wheel;

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use dinorex_term::{CursorDefaults, Screen, Target, Terminal};
use gpui::{
    ClipboardItem, Context, Entity, IntoElement, Modifiers, MouseButton, Pixels, Point, Render,
    TestAppContext, VisualTestContext, Window, div, prelude::*,
};
use rex_client::{BlockId, Input, MouseAction, Options, Rex, SessionId, TerminalOutput};
use tokio::sync::mpsc::Sender;

use crate::leader::{leader, set_leader};
use crate::{TerminalEvent, TerminalView};

const LEFT: MouseButton = MouseButton::Left;
const MOUSE_ON: &str = "\x1b[?1003h";

struct Both(Vec<Entity<TerminalView>>);

impl Render for Both {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let half = |view: &Entity<TerminalView>| div().w_1_2().h_full().child(view.clone());
        div().flex().size_full().children(self.0.iter().map(half))
    }
}

struct Side {
    view: Entity<TerminalView>,
    output: Sender<TerminalOutput>,
    inputs: Receiver<Input>,
    events: Receiver<TerminalEvent>,
}

/// Opens two terminals that show these texts. The first one has the keyboard.
fn open<'a>(
    texts: [&str; 2],
    cx: &'a mut TestAppContext,
) -> ([Side; 2], &'a mut VisualTestContext) {
    // Terminals have a thread of their own.
    cx.executor().allow_parking();
    cx.update(|cx| {
        dinorex_ui::init(Default::default(), cx);
        crate::init(cx);
        crate::bind(cx);
    });
    let options = Options {
        address: PathBuf::from("/nowhere/rex.sock").into(),
        ..Options::default()
    };
    let (rex, _) = Rex::start(options).unwrap();
    let mut sides = Vec::new();
    let (_, cx) = cx.add_window_view(|window, cx| {
        for text in texts {
            sides.push(side(text, &rex, window, cx));
        }
        Both(sides.iter().map(|side| side.view.clone()).collect())
    });
    let sides: [Side; 2] = sides.try_into().ok().unwrap();
    for (side, text) in sides.iter().zip(texts) {
        let mut screen = Screen::new(80, 24).unwrap();
        screen.write(text.as_bytes());
        let snapshot = screen.snapshot().unwrap();
        side.send(TerminalOutput::Snapshot(snapshot.into()));
        side.wait(cx, |view| !view.frame.lines.is_empty());
    }
    let first = sides[0].view.clone();
    cx.update(|window, cx| first.update(cx, |view, cx| view.focus(window, cx)));
    cx.run_until_parked();
    (sides, cx)
}

fn side(text: &str, rex: &Rex, window: &mut Window, cx: &mut Context<Both>) -> Side {
    let (output, source) = tokio::sync::mpsc::channel(64);
    let (input, inputs) = channel();
    let send = move |sent: &Input| drop(input.send(sent.clone()));
    let terminal = Terminal::start(source, send, CursorDefaults::default());
    let (session, block) = (SessionId::new("s"), BlockId::new(text));
    let view = cx.new(|cx| TerminalView::new(terminal, rex, &session, &block, window, cx));
    let (event, events) = channel();
    cx.subscribe(&view, move |_, _, sent: &TerminalEvent, _| {
        drop(event.send(sent.clone()))
    })
    .detach();
    Side {
        view,
        output,
        inputs,
        events,
    }
}

impl Side {
    fn send(&self, output: TerminalOutput) {
        self.output.blocking_send(output).unwrap();
    }

    fn write(&self, text: &str) {
        self.send(TerminalOutput::Bytes(text.as_bytes().to_vec().into()));
    }

    /// The terminal has its own thread: this gives it some time.
    #[track_caller]
    fn wait(&self, cx: &mut VisualTestContext, done: impl Fn(&TerminalView) -> bool) {
        let end = Instant::now() + Duration::from_secs(5);
        while !self.view.read_with(cx, |view, _| done(view)) {
            assert!(Instant::now() < end, "it did not come");
            settle(cx);
        }
    }

    fn cell(&self, column: f32, row: f32, cx: &mut VisualTestContext) -> Point<Pixels> {
        self.view
            .read_with(cx, |view, _| view.grid.unwrap().place(column, row))
    }

    /// The mouse the program was told about.
    fn mouse(&self) -> Vec<MouseAction> {
        let inputs = self.inputs.try_iter();
        inputs
            .filter_map(|input| match input {
                Input::Mouse(mouse) => Some(mouse.action),
                _ => None,
            })
            .collect()
    }

    fn opened(&self) -> Vec<Target> {
        let events = self.events.try_iter();
        events
            .filter_map(|event| match event {
                TerminalEvent::Open(target) => Some(target),
                _ => None,
            })
            .collect()
    }
}

fn settle(cx: &mut VisualTestContext) {
    std::thread::sleep(Duration::from_millis(5));
    cx.run_until_parked();
}

/// Long enough for the terminals to have done all they were asked.
fn rest(cx: &mut VisualTestContext) {
    for _ in 0..10 {
        settle(cx);
    }
}

fn address(text: &str) -> Target {
    Target::Address(text.into())
}

#[gpui::test]
fn a_link_opens_when_the_pointer_moves_a_little(cx: &mut TestAppContext) {
    let ([side, _], cx) = open(["see https://a.example/b", ""], cx);
    let ctrl = Modifiers::control();
    let (from, to) = (side.cell(6.2, 0.5, cx), side.cell(8.4, 0.6, cx));
    cx.simulate_mouse_move(from, None, ctrl);
    side.wait(cx, |view| view.links.is_shown());
    cx.simulate_mouse_down(from, LEFT, ctrl);
    cx.simulate_mouse_move(to, LEFT, ctrl);
    cx.simulate_mouse_up(to, LEFT, ctrl);
    rest(cx);
    assert_eq!(side.opened(), [address("https://a.example/b")]);

    // Away from the link, the click is given up.
    cx.simulate_mouse_move(from, None, ctrl);
    side.wait(cx, |view| view.links.is_shown());
    cx.simulate_mouse_down(from, LEFT, ctrl);
    let away = side.cell(1.0, 0.5, cx);
    cx.simulate_mouse_move(away, LEFT, ctrl);
    cx.simulate_mouse_up(away, LEFT, ctrl);
    rest(cx);
    assert_eq!(side.opened(), []);
}

#[gpui::test]
fn the_menu_knows_its_link(cx: &mut TestAppContext) {
    let ([side, _], cx) = open(["see https://a.example/b", ""], cx);
    let at = side.cell(6.2, 0.5, cx);
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    rest(cx);
    let target = address("https://a.example/b");
    let is_menu = |event| match event {
        TerminalEvent::Menu { position, link } => position == at && link.as_ref() == Some(&target),
        _ => false,
    };
    assert!(side.events.try_iter().any(is_menu));
    cx.dispatch_action(crate::CopyLink);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("https://a.example/b"));
    cx.dispatch_action(crate::OpenLink);
    assert_eq!(side.opened(), [target]);
}

#[gpui::test]
fn a_link_that_moved_away_does_not_open(cx: &mut TestAppContext) {
    let ([side, _], cx) = open(["https://a.example", ""], cx);
    let ctrl = Modifiers::control();
    let at = side.cell(6.2, 0.5, cx);
    cx.simulate_mouse_move(at, None, ctrl);
    side.wait(cx, |view| view.links.is_shown());
    side.write("\r\x1b[2Khttps://b.example");
    side.wait(cx, |view| view.frame.lines[0].row.text.contains('b'));
    rest(cx);
    cx.simulate_mouse_down(at, LEFT, ctrl);
    cx.simulate_mouse_up(at, LEFT, ctrl);
    rest(cx);
    assert_eq!(side.opened(), [address("https://b.example")]);
    // Between the press and the release.
    cx.simulate_mouse_down(at, LEFT, ctrl);
    side.write("\r\x1b[2Kwords, only words");
    rest(cx);
    cx.simulate_mouse_up(at, LEFT, ctrl);
    rest(cx);
    assert_eq!(side.opened(), []);
}

#[gpui::test]
fn only_the_view_of_the_click_writes_the_primary_selection(cx: &mut TestAppContext) {
    let ([one, two], cx) = open(["one", "two"], cx);
    for side in [&one, &two] {
        cx.update(|_, cx| side.view.read(cx).terminal.select_all());
        side.wait(cx, |view| view.has_selection());
    }
    let mark = ClipboardItem::new_string("mark".into());
    cx.update(|_, cx| cx.write_to_primary(mark.clone()));
    let nowhere = side_edge(&one, cx);
    cx.simulate_mouse_up(nowhere, LEFT, Modifiers::none());
    rest(cx);
    assert_eq!(cx.update(|_, cx| cx.read_from_primary()), Some(mark));

    let (from, to) = (one.cell(0.1, 0.5, cx), one.cell(2.9, 0.5, cx));
    cx.simulate_mouse_down(from, LEFT, Modifiers::none());
    cx.simulate_mouse_move(to, LEFT, Modifiers::none());
    cx.simulate_mouse_up(to, LEFT, Modifiers::none());
    rest(cx);
    let text = cx.update(|_, cx| cx.read_from_primary()).unwrap().text();
    assert_eq!(text.as_deref(), Some("one"));
}

/// In the space around the cells.
fn side_edge(side: &Side, cx: &mut VisualTestContext) -> Point<Pixels> {
    side.view.read_with(cx, |view, _| view.mouse.pane.origin)
}

/// One pixel over 4 columns and 2 rows.
fn pixel(color: &str) -> String {
    format!("\x1b[H\x1b_Ga=T,f=32,s=1,v=1,i=7,c=4,r=2,q=2;{color}\x1b\\")
}

#[gpui::test]
fn an_image_stays_until_the_next_one_is_ready(cx: &mut TestAppContext) {
    let ([side, _], cx) = open(["", ""], cx);
    side.write(&pixel("/wAA/w=="));
    side.wait(cx, |view| view.images.ready.len() == 1);
    // Drawn at once, before anything runs in the background.
    side.write(&pixel("AAD//w=="));
    std::thread::sleep(Duration::from_millis(50));
    let textures = cx.update(|window, cx| {
        side.view.update(cx, |view, cx| {
            let frame = view.terminal.frame();
            view.follow(&frame, cx);
            view.images.textures(&frame, window, cx)
        })
    });
    assert_eq!(
        side.view
            .read_with(cx, |view, _| view.frame.images[0].pixels.rgba.clone()),
        [0, 0, 255, 255]
    );
    assert!(textures[0].is_some());
    side.write("\x1b_Ga=d,q=2\x1b\\");
    side.wait(cx, |view| view.images.ready.is_empty());
}

fn text(text: &str) -> Input {
    Input::Text(text.into())
}

#[gpui::test]
fn what_is_typed_after_a_paste_comes_after_it(cx: &mut TestAppContext) {
    let ([side, _], cx) = open(["", ""], cx);
    let (other_program, answer) = futures::channel::oneshot::channel();
    let sent = || -> Vec<Input> { side.inputs.try_iter().collect() };
    sent();
    side.view.update(cx, |view, cx| {
        let slow = cx.background_spawn(async { answer.await.ok() });
        let primary = ClipboardItem::new_string("two".into());
        view.type_input(text("a"), cx);
        view.paste_from(slow, None, cx);
        view.type_input(text("b"), cx);
        cx.write_to_primary(primary);
        view.paste_primary(cx);
        view.type_input(text("c"), cx);
    });
    rest(cx);
    // The window goes on while the other program is slow.
    assert_eq!(sent(), [text("a")]);
    let one = ClipboardItem::new_string("one".into());
    other_program.send(one).unwrap();
    rest(cx);
    let paste = |text: &str| Input::Paste(text.into());
    assert_eq!(sent(), [paste("one"), text("b"), paste("two"), text("c")]);
}

#[gpui::test]
fn a_paste_comes_after_the_keys_that_wait_for_a_shortcut(cx: &mut TestAppContext) {
    let ([side, _], cx) = open(["", ""], cx);
    cx.update(|_, cx| cx.write_to_primary(ClipboardItem::new_string("one".into())));
    side.inputs.try_iter().for_each(drop);
    side.view.update(cx, |view, cx| {
        view.keep_keys();
        view.type_input(text("j"), cx);
    });
    let at = side.cell(3.5, 3.5, cx);
    cx.simulate_mouse_down(at, MouseButton::Middle, Modifiers::none());
    rest(cx);
    let sent: Vec<_> = side.inputs.try_iter().collect();
    assert_eq!(sent, [text("j"), Input::Paste("one".into())]);
    // The app forgets the sequence.
    let mut events = side.events.try_iter();
    assert!(events.any(|event| matches!(event, TerminalEvent::Written)));
}

#[gpui::test]
fn a_drop_is_a_paste_that_asks_first(cx: &mut TestAppContext) {
    let ([side, _], cx) = open(["", ""], cx);
    let sent = || -> Vec<Input> { side.inputs.try_iter().collect() };
    sent();
    let risky = ClipboardItem::new_string("rm x\n".into());
    side.view
        .update(cx, |view, cx| view.drop_item(risky, None, cx));
    rest(cx);
    assert_eq!(sent(), []);
    cx.simulate_keystrokes("escape");
    assert_eq!(sent(), []);
}

#[gpui::test]
fn dropped_files_go_to_the_server_before_the_keys_that_follow(cx: &mut TestAppContext) {
    let ([side, _], cx) = open(["", ""], cx);
    side.inputs.try_iter().for_each(drop);
    side.events.try_iter().for_each(drop);
    let files = gpui::ExternalPaths(["/tmp/a b".into(), "/tmp/c".into()].into_iter().collect());
    let files = ClipboardItem {
        entries: vec![gpui::ClipboardEntry::ExternalPaths(files)],
    };
    let at = side.cell(3.5, 2.5, cx);
    side.view.update(cx, |view, cx| {
        assert_eq!(view.server_cell(at), Some(rex_client::Cell { x: 3, y: 2 }));
        view.drop_item(files, Some(at), cx);
        view.type_input(text("b"), cx);
    });
    assert_eq!(side.inputs.try_iter().collect::<Vec<_>>(), []);
    rest(cx);
    // The files are not there, but the keys go on.
    let events: Vec<_> = side.events.try_iter().collect();
    let mut sending = events.iter();
    assert!(
        sending.any(|event| matches!(event, TerminalEvent::Sending(files) if files.count == 2))
    );
    let mut failed = events.iter();
    assert!(failed.any(|event| matches!(event, TerminalEvent::PasteFailed(_))));
    assert_eq!(side.inputs.try_iter().collect::<Vec<_>>(), [text("b")]);
}

#[gpui::test]
fn every_link_on_screen_can_be_previewed(cx: &mut TestAppContext) {
    let shown = "https://a.b/1 https://a.b/2\r\nhttps://a.b/1";
    let ([side, _], cx) = open([shown, ""], cx);
    let address = |name: &str| Target::Address(format!("https://a.b/{name}"));
    let previews = |cx: &mut VisualTestContext| {
        rest(cx);
        let events = side.events.try_iter().filter_map(|event| match event {
            TerminalEvent::Preview(links, at) => Some((links, at)),
            _ => None,
        });
        events.collect::<Vec<_>>()
    };
    let second = side.cell(16.5, 0.5, cx);
    cx.simulate_mouse_move(second, None, Modifiers::none());
    cx.update(|window, cx| {
        side.view
            .update(cx, |view, cx| view.preview_links(window, cx))
    });
    let both = vec![address("1"), address("2")];
    assert_eq!(previews(cx), [(both, 1)]);

    let keys = Modifiers::control_shift();
    cx.simulate_mouse_move(second, None, keys);
    side.wait(cx, |view| view.links.is_shown());
    cx.simulate_mouse_down(second, LEFT, keys);
    cx.simulate_mouse_up(second, LEFT, keys);
    assert_eq!(previews(cx), [(vec![address("2")], 0)]);
    assert_eq!(side.opened(), []);
}

#[gpui::test]
fn what_is_typed_does_not_answer_a_risky_paste(cx: &mut TestAppContext) {
    let ([side, _], cx) = open(["", ""], cx);
    let sent = || -> Vec<Input> { side.inputs.try_iter().collect() };
    sent();
    let risky = |view: &mut TerminalView, cx: &mut Context<TerminalView>| {
        let item = ClipboardItem::new_string("rm x\n".into());
        view.paste_from(gpui::Task::ready(Some(item)), None, cx);
        view.type_input(text("b"), cx);
    };
    side.view.update(cx, risky);
    rest(cx);
    assert_eq!(sent(), []);
    calm();
    cx.simulate_keystrokes("enter");
    assert_eq!(sent(), [Input::Paste("rm x\n".into()), text("b")]);
    side.view.update(cx, risky);
    rest(cx);
    cx.simulate_keystrokes("escape");
    assert_eq!(sent(), [text("b")]);
}

#[gpui::test]
fn a_drag_stays_with_the_pane_where_it_began(cx: &mut TestAppContext) {
    let ([one, two], cx) = open([MOUSE_ON, MOUSE_ON], cx);
    for side in [&one, &two] {
        side.wait(cx, |view| view.program_has_mouse());
        side.mouse();
    }
    let none = Modifiers::none();
    let (from, to) = (one.cell(3.5, 3.5, cx), two.cell(3.5, 3.5, cx));
    cx.simulate_mouse_down(from, LEFT, none);
    cx.simulate_mouse_move(to, LEFT, none);
    cx.simulate_mouse_up(to, LEFT, none);
    let expected = [
        MouseAction::Press,
        MouseAction::Motion,
        MouseAction::Release,
    ];
    assert_eq!(one.mouse(), expected);
    assert_eq!(two.mouse(), []);
    // From a place that is not a terminal, such as a divider.
    let nowhere = side_edge(&two, cx) - gpui::point(gpui::px(0.), gpui::px(5.));
    cx.simulate_mouse_move(nowhere, LEFT, none);
    assert_eq!((one.mouse(), two.mouse()), (vec![], vec![]));
}

#[gpui::test]
fn a_button_held_in_a_hidden_tab_is_let_go(cx: &mut TestAppContext) {
    let ([side, _], cx) = open([&format!("text{MOUSE_ON}"), ""], cx);
    side.wait(cx, |view| view.program_has_mouse());
    side.mouse();
    let none = Modifiers::none();
    let at = side.cell(3.5, 3.5, cx);
    cx.simulate_mouse_down(at, LEFT, none);
    for visible in [false, true] {
        cx.update(|window, cx| {
            side.view
                .update(cx, |view, cx| view.set_visible(visible, window, cx))
        });
    }
    assert_eq!(side.mouse(), [MouseAction::Press, MouseAction::Release]);
    let other = side.cell(5.5, 5.5, cx);
    cx.simulate_mouse_move(other, None, none);
    let held = side.inputs.try_iter().any(|input| match input {
        Input::Mouse(mouse) => mouse.button.is_some(),
        _ => false,
    });
    assert!(!held);
}

#[gpui::test]
fn a_terminal_that_failed_can_be_opened_again(cx: &mut TestAppContext) {
    let ([side, _], cx) = open(["", ""], cx);
    let error = rex_client::Error::Stream("broken".into());
    side.send(TerminalOutput::Ended(Some(error)));
    side.wait(cx, |view| view.has_failed());
    cx.simulate_keystrokes("enter");
    side.wait(cx, |view| !view.has_failed());
}

#[gpui::test]
fn the_size_of_all_panes_adds_to_the_one_of_a_pane(cx: &mut TestAppContext) {
    let ([one, two], cx) = open(["", ""], cx);
    let size = |side: &Side, cx: &mut VisualTestContext| {
        side.view
            .read_with(cx, |view, cx| view.font_size(cx).as_f32())
    };
    let start = size(&one, cx);
    cx.simulate_keystrokes("ctrl-= ctrl-alt-= ctrl-alt-=");
    assert_eq!((size(&one, cx), size(&two, cx)), (start + 3., start + 2.));
    cx.simulate_keystrokes("ctrl-alt-0");
    assert_eq!((size(&one, cx), size(&two, cx)), (start + 1., start));
    cx.simulate_keystrokes("ctrl-0");
    assert_eq!(size(&one, cx), start);
}

/// Long enough for a question to have been seen.
fn calm() {
    std::thread::sleep(Duration::from_millis(600));
}

fn is_asked(side: &Side, cx: &mut VisualTestContext) -> bool {
    side.view.read_with(cx, |view, _| view.question.is_some())
}

#[gpui::test]
fn an_enter_typed_before_a_question_does_not_answer_it(cx: &mut TestAppContext) {
    let ([side, _], cx) = open(["", ""], cx);
    side.view.update(cx, |view, cx| {
        view.drop_item(ClipboardItem::new_string("rm x\n".into()), None, cx);
    });
    rest(cx);
    side.inputs.try_iter().for_each(drop);
    cx.simulate_keystrokes("enter");
    assert!(is_asked(&side, cx), "just typed");
    calm();
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: gpui::Keystroke::parse("enter").unwrap(),
        is_held: true,
        prefer_character_input: false,
    });
    assert!(is_asked(&side, cx), "still held");
    calm();
    cx.simulate_keystrokes("enter");
    assert!(!is_asked(&side, cx));
    let sent: Vec<_> = side.inputs.try_iter().collect();
    assert_eq!(sent, [Input::Paste("rm x\n".into())]);
}

#[gpui::test]
fn a_question_does_not_replace_another(cx: &mut TestAppContext) {
    let ([side, _], cx) = open(["", ""], cx);
    cx.update(|window, _| window.activate_window());
    side.inputs.try_iter().for_each(drop);
    let (other_program, answer) = futures::channel::oneshot::channel();
    side.view.update(cx, |view, cx| {
        let slow = cx.background_spawn(async { answer.await.ok() });
        view.paste_from(slow, None, cx);
    });
    side.write(ASK_CLIPBOARD);
    side.wait(cx, |view| view.question.is_some());
    let risky = ClipboardItem::new_string("rm x\n".into());
    other_program.send(risky).unwrap();
    rest(cx);
    // The first escape is for the clipboard, the second one for the paste.
    for is_left in [true, false] {
        cx.simulate_keystrokes("escape");
        rest(cx);
        assert_eq!(is_asked(&side, cx), is_left);
    }
    assert_eq!(side.inputs.try_iter().count(), 0);
}

const ASK_CLIPBOARD: &str = "\x1b]52;c;?\x07";

#[gpui::test]
fn only_a_yes_gives_the_clipboard(cx: &mut TestAppContext) {
    let ([used, other], cx) = open(["", ""], cx);
    cx.update(|window, _| window.activate_window());
    other.write(ASK_CLIPBOARD);
    used.write(ASK_CLIPBOARD);
    used.wait(cx, |view| view.question.is_some());
    rest(cx);
    assert!(!other.view.read_with(cx, |view, _| view.question.is_some()));

    // The end of a line that the user was typing does not answer.
    cx.simulate_keystrokes("a enter");
    assert!(used.view.read_with(cx, |view, _| view.question.is_some()));
    cx.simulate_keystrokes("escape");
    assert!(used.view.read_with(cx, |view, _| view.question.is_none()));

    used.write(ASK_CLIPBOARD);
    used.wait(cx, |view| view.question.is_some());
    calm();
    cx.simulate_keystrokes("enter");
    assert!(!is_asked(&used, cx));
    // Without a server nobody knows which program it is.
    rest(cx);
    let mut events = used.events.try_iter();
    assert!(events.any(|event| matches!(event, TerminalEvent::ClipboardKept)));
}

fn is_not_connected(event: &TerminalEvent) -> bool {
    matches!(
        event,
        TerminalEvent::PasteFailed(rex_client::Error::NotConnected)
    )
}

#[gpui::test]
fn a_large_paste_does_not_block_what_follows(cx: &mut TestAppContext) {
    let ([side, _], cx) = open(["", ""], cx);
    side.inputs.try_iter().for_each(drop);
    // Each quote takes two bytes on its way.
    let large = ClipboardItem::new_string("\"".repeat(600_000));
    side.view.update(cx, |view, cx| {
        view.paste_from(gpui::Task::ready(Some(large)), None, cx);
        view.type_input(text("b"), cx);
    });
    rest(cx);
    // There is no server here.
    assert!(side.events.try_iter().any(|event| is_not_connected(&event)));
    assert_eq!(side.inputs.try_iter().collect::<Vec<_>>(), [text("b")]);
}

#[gpui::test]
fn a_script_opens_only_after_a_warning(cx: &mut TestAppContext) {
    let path = std::env::temp_dir().join(format!("dinorex-script-{}", std::process::id()));
    std::fs::write(&path, "#!/bin/sh\n").unwrap();
    let shown = format!("\x1b]8;;file://{}\x07run\x1b]8;;\x07", path.display());
    let ([side, _], cx) = open([&shown, ""], cx);
    // The shell says that the files are the ones of this machine.
    side.write("\x1b]7;file://localhost/tmp\x07");
    side.wait(cx, |view| view.frame.folder.is_some());
    let at = side.cell(1.2, 0.5, cx);
    for answer in ["escape", "enter"] {
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        rest(cx);
        cx.dispatch_action(crate::OpenLink);
        side.wait(cx, |view| view.question.is_some());
        assert_eq!(side.opened(), []);
        calm();
        cx.simulate_keystrokes(answer);
    }
    std::fs::remove_file(&path).unwrap();
    let target = Target::File {
        path,
        line: None,
        column: None,
    };
    assert_eq!(side.opened(), [target]);
}

#[gpui::test]
fn a_hidden_terminal_takes_its_size_back_when_it_shows(cx: &mut TestAppContext) {
    let ([left, right], cx) = open(["left", "right"], cx);
    let show = |visible: bool, cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            let view = right.view.clone();
            view.update(cx, |view, cx| view.set_visible(visible, window, cx));
        });
        cx.run_until_parked();
    };
    let block = BlockId::new("right");
    cx.update(|window, _| window.activate_window());
    show(false, cx);
    // Another window shows the same block meanwhile.
    cx.update(|_, cx| set_leader(&block, left.view.downgrade(), cx));
    show(true, cx);
    let leads = cx.update(|_, cx| leader(&block, cx) == Some(right.view.clone()));
    assert!(leads);
}
