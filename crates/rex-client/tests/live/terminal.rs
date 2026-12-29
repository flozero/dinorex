use std::time::{Duration, Instant};

use rex_client::*;

use crate::client::*;
use crate::server::Server;

const SIZE: TermSize = TermSize {
    columns: 91,
    rows: 27,
    cell_width_px: 9,
    cell_height_px: 18,
};

#[test]
#[ignore = "needs the rex command"]
fn a_stream_has_the_screen_then_everything_in_order() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    let rex = &client.rex;
    let (session, block) = client.session("a", &BlockSpec::command(&["sh"]));
    rex.own_blocks(&session, std::slice::from_ref(&block))
        .unwrap();
    client.wait("our block", |state| state.owns(&block));
    let mut terminal = rex.open_terminal(&session, &block).unwrap();
    let TerminalOutput::Snapshot(snapshot) = next(&mut terminal) else {
        panic!("no snapshot first");
    };
    assert!(snapshot.starts_with(b"GHOSTSNP"));
    assert!(matches!(next(&mut terminal), TerminalOutput::Resize(_)));

    // Only the last size of a drag must stay.
    for columns in 60..=SIZE.columns {
        let size = TermSize { columns, ..SIZE };
        rex.resize_terminal(&session, &block, size).unwrap();
    }
    let theme = Theme {
        background: "011627".into(),
        palette: vec!["1=ff0000".into()],
        ..Theme::default()
    };
    rex.set_theme(&session, &block, &theme).unwrap();
    let mut sized = false;
    let mut themed = false;
    while !(sized && themed) {
        match next(&mut terminal) {
            TerminalOutput::Resize(size) => sized = size.cols == SIZE.columns,
            TerminalOutput::Theme(theme) => {
                assert!(theme.background.unwrap().ends_with("011627"));
                themed = true;
            }
            _ => {}
        }
    }
    let size = rex.terminal_size(&session, &block).wait().unwrap();
    assert_eq!((size.columns, size.rows), (91, 27));

    let run = |command: &str| {
        let command = Input::Paste(command.to_owned());
        rex.input(&session, &block, &command).unwrap();
        rex.input(&session, &block, &Input::Key(Key::press("enter")))
            .unwrap();
    };
    run("printf 'a%s' b");
    read_until(&mut terminal, "ab");
    run("exit 3");
    loop {
        match next(&mut terminal) {
            TerminalOutput::Bytes(_) => {}
            TerminalOutput::Exited { code } => {
                assert_eq!(code, 3);
                break;
            }
            // The server closes it itself when the shell was there for some time.
            TerminalOutput::Ended(None) => return,
            other => panic!("unexpected {other:?}"),
        }
    }
    // The terminal of a program that fails at its start stays.
    let _ = rex.close_block(&session, &block, Duration::ZERO);
    while next(&mut terminal) != TerminalOutput::Ended(None) {}
}

#[test]
#[ignore = "needs the rex command"]
fn a_large_scrollback_comes_in_one_snapshot() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    let script = "i=0; while [ $i -lt 6000 ]; do printf 'line %0100d\\n' $i; i=$((i+1)); done; \
                  printf done; exec cat";
    let (session, block) = client.session("a", &BlockSpec::command(&["sh", "-c", script]));
    let end = Instant::now() + Duration::from_secs(15);
    while !client
        .rex
        .text(&session, &block)
        .wait()
        .unwrap()
        .ends_with("done")
    {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(50));
    }
    for _ in 0..3 {
        // Opened again at once after the last reader left.
        let mut terminal = client.rex.open_terminal(&session, &block).unwrap();
        let snapshot = loop {
            match next(&mut terminal) {
                TerminalOutput::Snapshot(snapshot) => break snapshot,
                TerminalOutput::Reconnecting => {}
                other => panic!("unexpected {other:?}"),
            }
        };
        assert!(snapshot.len() > 200_000, "{} bytes", snapshot.len());
        assert!(matches!(next(&mut terminal), TerminalOutput::Resize(_)));
    }
}

#[test]
#[ignore = "needs the rex command"]
fn a_flood_arrives_whole_even_with_a_slow_reader() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    let rex = &client.rex;
    const LAST: usize = 5_000_000;
    let script = format!("read go; seq 1 {LAST}; exec cat");
    let (session, block) = client.session("a", &BlockSpec::command(&["sh", "-c", &script]));
    let mut terminal = rex.open_terminal(&session, &block).unwrap();
    assert!(matches!(next(&mut terminal), TerminalOutput::Snapshot(_)));
    rex.input(&session, &block, &Input::Key(Key::press("enter")))
        .unwrap();

    let start = Instant::now();
    let mut bytes = 0;
    let mut expected = 1;
    let mut line = Vec::new();
    let mut parts = 0;
    while expected <= LAST {
        let TerminalOutput::Bytes(data) = next(&mut terminal) else {
            continue;
        };
        bytes += data.len();
        parts += 1;
        if parts == 20 {
            // The app stops for a while: calls must still be answered.
            std::thread::sleep(Duration::from_millis(500));
            let asked = Instant::now();
            rex.terminal_size(&session, &block).wait().unwrap();
            assert!(asked.elapsed() < Duration::from_secs(1));
        }
        for byte in data {
            if byte != b'\n' {
                line.push(byte);
                continue;
            }
            let number = String::from_utf8_lossy(&line);
            if let Ok(number) = number.trim().parse::<usize>() {
                assert_eq!(number, expected);
                expected += 1;
            }
            line.clear();
        }
    }
    println!("{bytes} bytes in {:?}", start.elapsed());
}

#[test]
#[ignore = "needs the rex command"]
fn two_streams_of_a_terminal_get_the_same_output() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    let rex = &client.rex;
    let (session, block) = client.session("a", &BlockSpec::command(&["sh"]));
    let mut first = rex.open_terminal(&session, &block).unwrap();
    assert!(matches!(next(&mut first), TerminalOutput::Snapshot(_)));
    let mut second = rex.open_terminal(&session, &block).unwrap();
    assert!(matches!(next(&mut second), TerminalOutput::Snapshot(_)));

    let run = |command: &str| {
        let command = Input::Paste(command.to_owned());
        rex.input(&session, &block, &command).unwrap();
        rex.input(&session, &block, &Input::Key(Key::press("enter")))
            .unwrap();
    };
    run("printf 'a%s' b");
    read_until(&mut first, "ab");
    read_until(&mut second, "ab");
    drop(first);
    run("printf 'c%s' d");
    read_until(&mut second, "cd");
}

/// The background that the stream tells next.
pub fn background(terminal: &mut TerminalStream) -> String {
    loop {
        if let TerminalOutput::Theme(theme) = next(terminal) {
            return theme.background.unwrap();
        }
    }
}

#[test]
#[ignore = "needs the rex command"]
fn the_theme_comes_back_with_the_block() {
    let server = Server::start();
    let one = Client::connect(&server.socket());
    let two = Client::connect(&server.socket());
    let (session, block) = one.session("a", &BlockSpec::command(&["cat"]));
    two.wait("the session", |state| state.session(&session).is_some());
    let mut terminal = one.rex.open_terminal(&session, &block).unwrap();
    let take = |client: &Client, background: &str| {
        let theme = Theme {
            background: background.into(),
            ..Theme::default()
        };
        let blocks = std::slice::from_ref(&block);
        client.rex.own_blocks(&session, blocks).unwrap();
        client.wait("our block", |state| state.owns(&block));
        client.rex.set_theme(&session, &block, &theme).unwrap();
    };
    take(&one, "011627");
    assert_eq!(background(&mut terminal), "011627");
    take(&two, "ffffff");
    assert_eq!(background(&mut terminal), "ffffff");
    // The client does not send the same theme again: the server still has it.
    take(&one, "011627");
    assert_eq!(background(&mut terminal), "011627");
}

#[test]
#[ignore = "needs the rex command"]
fn a_terminal_that_was_there_opens_without_asking_for_a_ticket() {
    let server = Server::start();
    let first = Client::connect(&server.socket());
    let (session, block) = first.session("a", &printing("hello"));
    let asked = || {
        let log = std::fs::read_to_string(server.folder.join("server.log")).unwrap();
        log.matches("netapi_method=data.connect").count()
    };
    let second = Client::connect(&server.socket());
    let mut terminal = second.rex.open_terminal(&session, &block).unwrap();
    read_until(&mut terminal, "hello");
    assert_eq!(asked(), 0);
    // The ticket was for one use.
    drop(terminal);
    let mut terminal = second.rex.open_terminal(&session, &block).unwrap();
    assert!(matches!(next(&mut terminal), TerminalOutput::Snapshot(_)));
    // It is asked again when the server has not seen the end of the first one.
    assert!(asked() >= 1);
}

#[test]
#[ignore = "needs the rex command"]
fn a_terminal_goes_on_in_another_session() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    let rex = &client.rex;
    let cat = BlockSpec::command(&["cat"]);
    let (a, block) = client.session("a", &cat);
    let (b, _) = client.session("b", &cat);
    let window = client.view(&a).windows[0].id.clone();
    let mut readers = vec![rex.open_terminal(&a, &block).unwrap()];
    assert!(matches!(next(&mut readers[0]), TerminalOutput::Snapshot(_)));

    // Opened again at once, as the app does. Back and forth, to be faster than the server.
    for (from, to) in [(&a, &b), (&b, &a), (&a, &b)] {
        rex.transfer_window(from, &window, to, None, true).unwrap();
        readers.push(rex.open_terminal(to, &block).unwrap());
    }
    let mut last = readers.pop().unwrap();
    drop(readers);
    rex.input(&b, &block, &Input::Text("moved".into())).unwrap();
    let mut text = String::new();
    while !text.contains("moved") {
        match next(&mut last) {
            TerminalOutput::Bytes(bytes) => text += &String::from_utf8_lossy(&bytes),
            TerminalOutput::Snapshot(bytes) => text = String::from_utf8_lossy(&bytes).into(),
            TerminalOutput::Ended(error) => panic!("ended: {error:?}"),
            _ => {}
        }
    }
}
