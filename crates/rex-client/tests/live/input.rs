use rex_client::*;

use crate::client::*;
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
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !client
        .rex
        .text(&session, &block)
        .wait()
        .unwrap()
        .contains("ready")
    {
        assert!(std::time::Instant::now() < end);
    }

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

#[test]
#[ignore = "needs the rex command"]
fn a_drag_without_mouse_reports_selects_on_the_server() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    let (session, block) = client.session("a", &printing("one two three"));
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !client
        .rex
        .text(&session, &block)
        .wait()
        .unwrap()
        .contains("three")
    {
        assert!(std::time::Instant::now() < end);
    }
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
