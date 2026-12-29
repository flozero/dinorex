use std::path::Path;

use dinorex_term::{Rgb, ScrollTo, Status};
use rex_client::{TermSize, Theme};

use crate::{run, text};

#[test]
#[ignore = "needs rex"]
fn a_snapshot_has_the_title_the_folder_and_the_colors() {
    let script = r"printf '\033]2;my title\033\\\033]7;file:///tmp\033\\\033]11;#102030\033\\ready'; exec cat";
    let mut setup = run(script);
    setup.wait_text("ready");
    setup.open_again();
    let frame = setup.wait_text("ready");
    assert_eq!(&*frame.title, "my title");
    assert_eq!(frame.folder.as_deref(), Some(Path::new("/tmp")));
    let background = Rgb {
        r: 0x10,
        g: 0x20,
        b: 0x30,
    };
    assert_eq!(frame.colors.background, background);
}

#[test]
#[ignore = "needs rex"]
fn the_theme_of_the_client_arrives() {
    let setup = run("printf ready; exec cat");
    setup.wait_text("ready");
    let theme = Theme {
        foreground: "d6deeb".into(),
        background: "011627".into(),
        ..Theme::default()
    };
    let rex = &setup.client.rex;
    rex.resize_terminal(&setup.session, &setup.block, size(80, 24))
        .unwrap();
    rex.set_theme(&setup.session, &setup.block, &theme).unwrap();
    setup.wait("the theme", |frame| frame.colors.background.b == 0x27);
}

#[test]
#[ignore = "needs rex"]
fn our_screen_is_the_one_of_the_server_after_many_resizes() {
    let script = r"i=0; while [ $i -lt 400 ]; do i=$((i+1)); printf '%s the quick brown fox jumps over the lazy dog again and again\n' $i; done; printf 'end\n'; exec cat";
    let setup = run(script);
    setup.wait_text("end");
    let rex = &setup.client.rex;
    let (session, block) = (&setup.session, &setup.block);
    for (columns, rows) in [(33, 20), (120, 12), (57, 40), (20, 9), (90, 30)] {
        rex.resize_terminal(session, block, size(columns, rows))
            .unwrap();
        let frame = setup.wait("the new size", |frame| {
            (frame.columns, frame.rows) == (columns, rows)
        });
        let theirs = rex.text(session, block).wait().unwrap();
        let ours = text(&frame);
        assert!(
            theirs.trim_end().ends_with(ours.trim_end()),
            "at {columns} by {rows}, ours:\n{ours}"
        );
    }
}

#[test]
#[ignore = "needs rex"]
fn the_end_of_a_program_is_seen_also_when_opened_later() {
    let mut setup = run("printf 'bye'; exit 3");
    setup.wait("the end", |frame| frame.status == Status::Exited(3));
    setup.open_again();
    setup.wait_text("bye");
    setup.wait("the end", |frame| frame.status == Status::Exited(3));
}

#[test]
#[ignore = "needs rex"]
fn the_scrollback_of_a_snapshot_is_there() {
    let mut setup = run("seq 1 5000; exec cat");
    setup.wait_text("5000");
    setup.open_again();
    setup.wait_text("5000");
    setup.terminal.scroll(ScrollTo::Top);
    let frame = setup.wait("the top", |frame| frame.scroll.top == 0.0);
    assert!(text(&frame).starts_with("1\n2\n3\n"));
    assert!(frame.scroll.total > 5000);
}

fn size(columns: u16, rows: u16) -> TermSize {
    TermSize {
        columns,
        rows,
        cell_width_px: 10,
        cell_height_px: 20,
    }
}

/// The server and the client forget the same old rows.
#[test]
#[ignore = "needs rex"]
fn a_long_scrollback_has_the_same_size_after_a_snapshot() {
    let mut setup = run("sleep 0.5; seq 1 400000; exec cat");
    let live = setup.wait_text("400000").scroll;
    setup.open_again();
    let restored = setup.wait_text("400000").scroll;
    assert_eq!(live.total, restored.total);
}
