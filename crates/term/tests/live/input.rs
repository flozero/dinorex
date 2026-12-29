use dinorex_term::Position;
use rex_client::{Input, Key, Mods, MouseButton};

use crate::run;

const AT: Position = Position { x: 4.5, y: 2.5 };

/// Shows every byte the program gets. `output` comes first.
fn echo(output: &str) -> String {
    format!("stty raw -echo; printf '{output}ready'; exec cat -v")
}

#[test]
#[ignore = "needs rex"]
fn keys_and_pastes_reach_the_program() {
    let setup = run(&echo(""));
    setup.wait_text("ready");
    setup.terminal.input(&Input::Key(Key::press("arrow_up")));
    setup.wait_text("^[[A");
    setup.terminal.input(&Input::Paste("pasted".into()));
    setup.wait_text("pasted");
}

#[test]
#[ignore = "needs rex"]
fn a_program_with_the_mouse_gets_reports() {
    let mut setup = run(&echo(r"\033[?1002h\033[?1006h"));
    setup.wait_text("ready");
    let none = Mods::default();
    setup.terminal.mouse_down(MouseButton::Left, AT, none);
    setup.wait_text("^[[<0;5;3M");
    let next = Position { x: 6.5, y: 2.5 };
    setup.terminal.mouse_move(next, none);
    setup.wait_text("^[[<32;7;3M");
    setup.terminal.mouse_up(MouseButton::Left, next, none);
    setup.wait_text("^[[<0;7;3m");
    setup.terminal.wheel(0.0, -2.0, next, none);
    setup.wait_text("^[[<64;7;3M^[[<64;7;3M");
    setup.terminal.wheel(1.0, 0.0, next, none);
    setup.wait_text("^[[<67;7;3M");
}

/// The server drops a wheel event here, so the arrows come from us.
#[test]
#[ignore = "needs rex"]
fn the_wheel_moves_a_pager() {
    let mut setup = run(&echo(r"\033[?1049h"));
    setup.wait_text("ready");
    setup.terminal.wheel(0.0, -2.0, AT, Mods::default());
    setup.wait_text("^[[A^[[A");
    setup.terminal.wheel(0.0, 1.0, AT, Mods::default());
    setup.wait_text("^[[B");
}
