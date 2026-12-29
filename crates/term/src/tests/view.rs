use super::*;
use crate::*;

#[test]
fn the_view_moves_by_lines_and_by_pages() {
    let mut screen = screen(&count(1, 30));
    for (to, first) in [
        (ScrollTo::Lines(-1.0), "25"),
        (ScrollTo::Pages(-1.0), "20"),
        (ScrollTo::Pages(0.5), "22"),
        (ScrollTo::Top, "1"),
        (ScrollTo::Lines(-3.0), "1"),
        (ScrollTo::Row(9.0), "10"),
        (ScrollTo::Lines(999.0), "26"),
        (ScrollTo::Top, "1"),
        (ScrollTo::Bottom, "26"),
    ] {
        screen.scroll(to).unwrap();
        assert_eq!(texts(&screen.frame().unwrap())[0], first, "{to:?}");
    }
}

#[test]
fn a_view_between_two_rows_has_one_more_line() {
    let mut screen = screen(&count(1, 30));
    screen.scroll(ScrollTo::Lines(-1.25)).unwrap();
    let frame = screen.frame().unwrap();
    assert_eq!(texts(&frame), ["24", "25", "26", "27", "28", "29"]);
    assert_eq!((frame.scroll.top, frame.scroll.shift()), (23.75, 0.75));
    assert!(!frame.scroll.at_bottom());
    screen.scroll(ScrollTo::Lines(0.75)).unwrap();
    let frame = screen.frame().unwrap();
    assert_eq!(texts(&frame)[0], "25");
    assert_eq!(frame.scroll.shift(), 0.5);
    screen.scroll(ScrollTo::Lines(0.75)).unwrap();
    let frame = screen.frame().unwrap();
    assert_eq!(texts(&frame), ["26", "27", "28", "29", "30"]);
    assert_eq!(
        frame.scroll,
        Scroll {
            total: 30,
            top: 25.0,
            visible: 5
        }
    );
    assert!(frame.scroll.at_bottom());
}

#[test]
fn the_view_stays_when_output_arrives_and_goes_down_when_typing() {
    let mut screen = screen(&count(1, 30));
    screen.scroll(ScrollTo::Lines(-4.5)).unwrap();
    let before = screen.frame().unwrap();
    screen.write(count(31, 60).as_bytes());
    let after = screen.frame().unwrap();
    assert_eq!(texts(&before), texts(&after));
    assert_eq!(before.scroll.top, after.scroll.top);
    assert_eq!(after.cursor, None);
    screen.typed().unwrap();
    let frame = screen.frame().unwrap();
    assert!(frame.scroll.at_bottom() && frame.cursor.is_some());
}

#[test]
fn clearing_the_scrollback_brings_the_view_back() {
    let mut screen = screen(&count(1, 30));
    screen.scroll(ScrollTo::Lines(-4.5)).unwrap();
    screen.write(b"\x1b[3J");
    let frame = screen.frame().unwrap();
    assert_eq!(
        frame.scroll,
        Scroll {
            total: 5,
            top: 0.0,
            visible: 5
        }
    );
}

#[test]
fn a_resize_wraps_the_text_again() {
    let mut screen = screen("abcdefghijklmnopqrst");
    screen.resize(&size(10, 5)).unwrap();
    let frame = screen.frame().unwrap();
    assert_eq!(texts(&frame), ["abcdefghij", "klmnopqrst", "", "", ""]);
    assert_eq!((frame.columns, frame.rows), (10, 5));
}

#[test]
fn a_snapshot_gives_the_same_screen() {
    let mut screen = screen(&format!("\x1b]2;t\x1b\\{}\x1b[31mred", count(1, 9)));
    let before = screen.frame().unwrap();
    let mut copy = Screen::from_snapshot(&screen.snapshot().unwrap()).unwrap();
    let after = copy.frame().unwrap();
    assert_eq!(texts(&before), texts(&after));
    assert_eq!(before.lines[4].row.key, after.lines[4].row.key);
    assert_eq!((before.scroll, before.title), (after.scroll, after.title));
}

#[test]
fn a_half_drawn_frame_is_not_shown() {
    let mut screen = screen("old");
    screen.frame().unwrap();
    let held = screen.write(b"\r\x1b[2Knew\x1b[?2026h\x1b[2J\x1b[Hhalf");
    assert!(held && screen.is_held());
    // The frame that was finished just before.
    assert_eq!(texts(&screen.frame().unwrap())[0], "new");
    screen.write(b" and whole\x1b[?2026l");
    assert_eq!(texts(&screen.frame().unwrap())[0], "half and whole");
    screen.write(b"\x1b[?2026h\r\x1b[2Kstuck");
    screen.stop_hold().unwrap();
    assert_eq!(texts(&screen.frame().unwrap())[0], "stuck");
}

#[test]
fn a_frame_that_nobody_would_see_is_not_read() {
    let mut screen = screen("old");
    screen.frame().unwrap();
    screen.write_and_look(b"\r\x1b[2Knew\x1b[?2026h", false);
    assert_eq!(texts(&screen.frame().unwrap())[0], "old");
    // One picture is enough for one part of the output.
    screen.write(b"\x1b[?2026l\r1\x1b[?2026h\r2\x1b[?2026l\x1b[?2026h");
    assert_eq!(texts(&screen.frame().unwrap())[0], "1ew");
    screen.write(b"\x1b[?2026l");
    assert_eq!(texts(&screen.frame().unwrap())[0], "2ew");
}

#[test]
fn the_modes_say_who_gets_the_mouse() {
    let mut screen = screen("");
    for (output, mouse, arrows) in [
        ("\x1b[?1000h", MouseReports::Clicks, false),
        ("\x1b[?1002h", MouseReports::Drags, false),
        ("\x1b[?1003h", MouseReports::Moves, false),
        (
            "\x1b[?1000l\x1b[?1002l\x1b[?1003l",
            MouseReports::None,
            false,
        ),
        ("\x1b[?1049h", MouseReports::None, true),
        ("\x1b[?1007l", MouseReports::None, false),
    ] {
        screen.write(output.as_bytes());
        let modes = screen.frame().unwrap().modes;
        assert_eq!(
            (modes.mouse, modes.wheel_is_arrows),
            (mouse, arrows),
            "{output:?}"
        );
    }
}
