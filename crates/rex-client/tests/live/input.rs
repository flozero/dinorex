use rex_client::*;

use crate::client::*;
use crate::folder::soon;
use crate::server::Server;

/// Shows what the program receives, with control characters visible.
fn echo(modes: &str) -> BlockSpec {
    let script = format!("stty raw -echo; printf '{modes}ready'; exec cat -v");
    BlockSpec::command(&["sh", "-c", &script])
}

fn mouse(action: MouseAction, x: u32) -> Input {
    Input::Mouse(Mouse {
        action,
        button: Some(MouseButton::Left),
        x,
        y: 2,
        pixel: None,
        mods: Mods::default(),
    })
}

#[test]
#[ignore = "needs the rex command"]
fn the_server_encodes_what_the_user_does() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    // Mouse with drags in SGR, focus reports, bracketed paste.
    let modes = r"\033[?1002h\033[?1006h\033[?1004h\033[?2004h";
    let (session, block) = client.session("a", &echo(modes));
    let mut terminal = client.rex.open_terminal(&session, &block).unwrap();
    // The stream must be there before what it has to show.
    read_until(&mut terminal, "ready");

    let ctrl_c = Key {
        mods: Mods {
            ctrl: true,
            ..Mods::default()
        },
        unshifted_codepoint: 'c' as u32,
        ..Key::press("key_c")
    };
    let letter = Key {
        text: "a".into(),
        unshifted_codepoint: 'a' as u32,
        ..Key::press("key_a")
    };
    let wheel = Wheel {
        x: 3,
        y: 2,
        delta_x: 0.0,
        delta_y: -1.0,
        mods: Mods::default(),
    };
    let inputs = [
        (Input::Key(letter), "a"),
        (Input::Key(ctrl_c), "^C"),
        (Input::Key(Key::press("arrow_up")), "^[[A"),
        (Input::Text("\u{e9}".into()), "M-CM-)"),
        (Input::Paste("two words".into()), "^[[200~two words^[[201~"),
        (mouse(MouseAction::Press, 3), "^[[<0;4;3M"),
        (mouse(MouseAction::Motion, 5), "^[[<32;6;3M"),
        (mouse(MouseAction::Release, 5), "^[[<0;6;3m"),
        (Input::Wheel(wheel), "^[[<64;4;3M"),
        (Input::Focus(false), "^[[O"),
        (Input::Focus(true), "^[[I"),
    ];
    let mut expected = String::new();
    for (input, seen) in &inputs {
        client.rex.input(&session, &block, input).unwrap();
        expected += seen;
    }
    // All at once, so this also proves the order.
    let mut text = String::new();
    while !text.contains(&expected) {
        if let TerminalOutput::Bytes(bytes) = next(&mut terminal) {
            text += &String::from_utf8_lossy(&bytes);
        }
        assert!(text.len() < 10_000, "{text}");
    }
}

/// A program that asks for every key as an escape code still gets the text of an input method.
#[test]
#[ignore = "needs the rex command"]
fn an_input_method_writes_in_programs_with_the_kitty_protocol() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    for flags in [1, 5, 15, 31] {
        let modes = format!(r"\033[>{flags}u");
        let (session, block) = client.session("a", &echo(&modes));
        let mut terminal = client.rex.open_terminal(&session, &block).unwrap();
        read_until(&mut terminal, "ready");
        for text in ["a", "\u{1ebf}", "\u{65e5}\u{672c}"] {
            let text = Input::Text(text.into());
            client.rex.input(&session, &block, &text).unwrap();
        }
        // As text, and not as the code of a key.
        read_until(&mut terminal, "aM-aM-:M-?M-fM-^WM-%M-fM-^\\M-,");
    }
}

#[test]
#[ignore = "needs the rex command"]
fn a_drag_without_mouse_reports_selects_on_the_server() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    let (session, block) = client.session("a", &printing("one two three"));
    let text = || client.rex.text(&session, &block).wait().unwrap();
    soon("the text", || text().contains("three"));
    for (action, x) in [
        (MouseAction::Press, 0),
        (MouseAction::Motion, 3),
        (MouseAction::Motion, 6),
        (MouseAction::Release, 6),
    ] {
        let Input::Mouse(at) = mouse(action, x) else {
            unreachable!()
        };
        let input = Input::Mouse(Mouse { y: 0, ..at });
        client.rex.input(&session, &block, &input).unwrap();
    }
    let text = client.block_event("the selection", |event| match event {
        BlockEvent::Selected(text) => Some(text),
        _ => None,
    });
    assert!(text.starts_with("one tw"), "{text:?}");
}

#[test]
#[ignore = "needs the rex command"]
fn a_large_paste_arrives_in_one_piece() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    let file = server.folder.join("pasted");
    let script = format!(
        "stty raw -echo; printf ready; exec cat > {}",
        file.display()
    );
    let (session, block) = client.session("a", &BlockSpec::command(&["sh", "-c", &script]));
    let mut terminal = client.rex.open_terminal(&session, &block).unwrap();
    read_until(&mut terminal, "ready");

    let lines = |bytes: usize| -> String {
        let lines = (0..bytes / 10).map(|line| format!("{line:09}\r"));
        lines.collect()
    };
    let text = lines(1_500_000);
    let paste = client.rex.paste_large(&session, &block, text.clone());
    paste.wait().unwrap();
    let size_there = || std::fs::metadata(&file).unwrap().len();
    soon("the paste", || size_there() >= text.len() as u64);
    assert!(std::fs::read(&file).unwrap() == text.as_bytes());

    // The longest one that goes as an input, of characters that take more room on their way.
    let mut size = 600_000;
    while !client.rex.takes_paste(&"\"".repeat(size)) {
        size -= 1000;
    }
    assert!(size > 500_000);
    let longest = Input::Paste("\"".repeat(size));
    client.rex.input(&session, &block, &longest).unwrap();
    let whole = (text.len() + size) as u64;
    soon("the longest one", || size_there() >= whole);

    let paste = client.rex.paste_large(&session, &block, lines(2_200_000));
    assert_eq!(paste.wait().unwrap_err().code(), Some("refused"));
}
