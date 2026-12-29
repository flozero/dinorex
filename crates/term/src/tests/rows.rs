use std::sync::Arc;

use rex_client::StreamTheme;

use super::*;
use crate::*;

fn rgb(r: u8, g: u8, b: u8) -> Rgb {
    Rgb { r, g, b }
}

/// The text and the style of each run of the first row.
fn runs(output: &str) -> Vec<(String, Style)> {
    let frame = screen(output).frame().unwrap();
    let row = &frame.lines[0].row;
    let mut runs = Vec::new();
    for run in &row.runs {
        runs.push((row.text[run.bytes.clone()].to_owned(), run.style));
    }
    runs
}

#[test]
fn a_row_has_its_text_its_cells_and_its_runs() {
    let frame = screen("a\x1b[1mb\u{65e5}c\x1b[0m d   ").frame().unwrap();
    let row = &frame.lines[0].row;
    assert_eq!(row.text, "ab\u{65e5}c d");
    let mut columns = Vec::new();
    for cell in &row.cells {
        columns.push((cell.column, cell.byte, cell.width()));
    }
    let expected = [
        (0, 0, 1),
        (1, 1, 1),
        (2, 2, 2),
        (4, 5, 1),
        (5, 6, 1),
        (6, 7, 1),
    ];
    assert_eq!(columns, expected);
    assert_eq!(row.runs.len(), 3);
    assert_eq!(row.runs[1].columns, 1..5);
    assert!(row.runs[1].style.bold);
    assert_eq!(row.runs[2].columns, 5..7);
    assert_eq!(row.runs[2].bytes, 6..8);
}

#[test]
fn every_style_arrives() {
    let styled = "\x1b[1;2;3;5;9;53;38;2;1;2;3;48;2;4;5;6;4:3;58;2;7;8;9mx";
    let expected = Style {
        foreground: rgb(1, 2, 3),
        bright: None,
        background: Some(rgb(4, 5, 6)),
        bold: true,
        italic: true,
        faint: true,
        blink: true,
        strikethrough: true,
        overline: true,
        underline: Underline::Curly,
        underline_color: Some(rgb(7, 8, 9)),
    };
    assert_eq!(runs(styled), [("x".to_owned(), expected)]);
    for (code, underline) in [
        ("4", Underline::Single),
        ("4:2", Underline::Double),
        ("4:4", Underline::Dotted),
        ("4:5", Underline::Dashed),
    ] {
        assert_eq!(runs(&format!("\x1b[{code}mx"))[0].1.underline, underline);
    }
}

#[test]
fn bold_text_of_the_palette_knows_its_bright_color() {
    let bright = |text: &str| runs(text)[0].1.bright;
    let red = runs("\x1b[91mx")[0].1.foreground;
    assert_eq!(bright("\x1b[1;31mx"), Some(red));
    assert_eq!(bright("\x1b[31mx"), None);
    assert_eq!(bright("\x1b[1;91mx"), None);
    assert_eq!(bright("\x1b[1mx"), None);
}

#[test]
fn inverse_and_hidden_text_are_applied() {
    let inverse = runs("\x1b[7;38;2;1;2;3mx");
    assert_eq!(inverse[0].1.background, Some(rgb(1, 2, 3)));
    assert_eq!(inverse[0].1.foreground, rgb(0x28, 0x2c, 0x34));
    let hidden = runs("\x1b[8;48;2;1;2;3msecret");
    assert_eq!(hidden[0].0, "      ");
}

#[test]
fn a_painted_end_of_row_stays() {
    let painted = runs("a\x1b[48;2;1;2;3m\x1b[K");
    assert_eq!(painted[0].0, "a");
    assert_eq!(painted[1].0.len(), 19);
    assert_eq!(painted[1].1.background, Some(rgb(1, 2, 3)));
    assert_eq!(runs("\x1b[4m  \x1b[0m   ")[0].0, "  ");
    assert_eq!(runs("     "), []);
}

#[test]
fn marks_and_emoji_stay_in_one_cell() {
    let text = "e\u{301}\u{1f469}\u{200d}\u{1f4bb}\u{1f1eb}\u{1f1f7}.";
    let frame = screen(text).frame().unwrap();
    let row = &frame.lines[0].row;
    assert_eq!(row.text, text);
    assert_eq!(row.cells.len(), 4);
    assert_eq!(row.cells[3].column, 5);
}

#[test]
fn only_changed_rows_are_new() {
    let mut screen = screen("one\r\ntwo\r\nthree");
    let before = screen.frame().unwrap();
    assert_eq!(screen.frame().unwrap(), before);
    screen.write(b"\x1b[2;1HTWO");
    let after = screen.frame().unwrap();
    for row in 0..5 {
        let same = Arc::ptr_eq(&before.lines[row].row, &after.lines[row].row);
        assert_eq!(same, row != 1, "row {row}");
    }
}

#[test]
fn a_line_keeps_its_id_and_its_row_when_it_scrolls() {
    let mut screen = screen(&count(1, 5));
    let before = screen.frame().unwrap();
    screen.write(b"\r\n6\r\n7");
    let after = screen.frame().unwrap();
    assert_eq!(texts(&after), ["3", "4", "5", "6", "7"]);
    for row in 0..3 {
        assert_eq!(before.lines[row + 2].id, after.lines[row].id);
        assert!(Arc::ptr_eq(
            &before.lines[row + 2].row,
            &after.lines[row].row
        ));
    }
}

#[test]
fn the_cursor_has_its_look() {
    let mut screen = screen("\x1b[5 q\u{65e5}\x1b[1;1H");
    let cursor = screen.frame().unwrap().cursor.unwrap();
    assert_eq!((cursor.column, cursor.row, cursor.wide), (0, 0, true));
    assert_eq!((cursor.shape, cursor.blinking), (CursorShape::Bar, true));
    // On the second half of the character.
    screen.write(b"\x1b[1;2H\x1b[2 q");
    let cursor = screen.frame().unwrap().cursor.unwrap();
    assert_eq!((cursor.column, cursor.wide), (0, true));
    assert_eq!((cursor.shape, cursor.blinking), (CursorShape::Block, false));
    screen.write(b"\x1b[?25l");
    assert_eq!(screen.frame().unwrap().cursor, None);
}

#[test]
fn the_user_chooses_the_cursor_of_programs_that_do_not() {
    let mut screen = screen("");
    let defaults = CursorDefaults {
        shape: Some(CursorShape::Bar),
        blinking: Some(true),
    };
    screen.set_cursor_defaults(defaults).unwrap();
    screen.write(b"\x1b[4 q\x1b[0 q");
    let cursor = screen.frame().unwrap().cursor.unwrap();
    assert_eq!((cursor.shape, cursor.blinking), (CursorShape::Bar, true));
}

#[test]
fn a_theme_changes_the_default_colors() {
    let mut screen = screen("a\x1b[31mb");
    let theme = StreamTheme {
        foreground: Some("d6deeb".into()),
        background: Some("#011627".into()),
        cursor: Some("80a4c2".into()),
        palette: vec!["1=ff0001".into(), "bad".into(), "999=000000".into()],
        scheme: None,
    };
    screen.set_theme(&theme).unwrap();
    let frame = screen.frame().unwrap();
    assert_eq!(frame.colors.background, rgb(1, 0x16, 0x27));
    assert_eq!(frame.colors.cursor, Some(rgb(0x80, 0xa4, 0xc2)));
    let runs = &frame.lines[0].row.runs;
    assert_eq!(runs[0].style.foreground, rgb(0xd6, 0xde, 0xeb));
    assert_eq!(runs[1].style.foreground, rgb(0xff, 0, 1));
    // A program has the last word.
    screen.write(b"\x1b]11;#102030\x1b\\\x1b]12;#405060\x1b\\");
    let colors = screen.frame().unwrap().colors;
    assert_eq!(colors.background, rgb(0x10, 0x20, 0x30));
    assert_eq!(colors.cursor, Some(rgb(0x40, 0x50, 0x60)));
    // Without colors, the built-in ones come back.
    screen.write(b"\x1b]111\x1b\\");
    screen.set_theme(&StreamTheme::default()).unwrap();
    let colors = screen.frame().unwrap().colors;
    assert_eq!(colors.background, rgb(0x28, 0x2c, 0x34));
}

#[test]
fn the_title_and_the_folder_follow_the_shell() {
    let mut screen = screen("\x1b]2;vim\x1b\\\x1b]7;file:///a%20b\x1b\\");
    let frame = screen.frame().unwrap();
    assert_eq!(&*frame.title, "vim");
    assert_eq!(frame.folder.as_deref(), Some("/a b".as_ref()));
    screen.write(b"\x1b]7;file://elsewhere.example/tmp\x1b\\");
    assert_eq!(screen.frame().unwrap().folder, None);
}

/// Any mix of output, scrolling and sizes gives the frame that a full read gives.
#[test]
fn a_frame_from_changes_is_the_same_as_a_full_one() {
    const PARTS: [&str; 16] = [
        "word ",
        "\r\n",
        "a much longer text that wraps\r\n",
        "\x1b[H",
        "\x1b[3;4H\x1b[31m\u{65e5}\x1b[0m",
        "\x1b[2J",
        "\x1b[K",
        "\x1b[L",
        "\x1b[2;4r\x1b[4;1H\n\n\x1b[r",
        "\x1b[M",
        "\x1b[44mblue\x1b[K\x1b[0m",
        "\x1b[?1049h",
        "\x1b[?1049l",
        "\x1b[5S",
        "\x1b[@",
        "\x1b[?5h\x1b[?5l",
    ];
    // A simple generator, the same numbers each time.
    let mut seed: u32 = 1;
    let mut random = |limit: u32| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 16) % limit
    };
    let mut screen = screen("");
    for step in 0..5000 {
        match random(12) {
            0 => screen.scroll(ScrollTo::Lines(-1.5)).unwrap(),
            1 => screen.scroll(ScrollTo::Lines(1.25)).unwrap(),
            2 => screen.scroll(ScrollTo::Bottom).unwrap(),
            3 if step % 10 == 0 => {
                let (columns, rows) = (5 + random(30) as u16, 2 + random(8) as u16);
                screen.resize(&size(columns, rows)).unwrap();
            }
            4 => screen.select_all().unwrap(),
            5 => screen.clear_selection().unwrap(),
            _ => {
                screen.write(PARTS[random(16) as usize].as_bytes());
            }
        }
        let frame = screen.frame().unwrap();
        assert_eq!(frame, screen.frame_from_scratch().unwrap(), "step {step}");
        let count = usize::from(frame.rows) + usize::from(frame.scroll.shift() > 0.0);
        assert_eq!(frame.lines.len(), count, "step {step}");
    }
}
