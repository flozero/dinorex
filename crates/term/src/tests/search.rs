use std::time::Duration;

use super::*;
use crate::ScrollTo;
use crate::place::Toward;
use crate::search::{Progress, Start};

/// Does all the work that the thread does in steps.
fn finish(screen: &mut Screen) {
    while screen.search_due().is_some() {
        let progress = screen.search_more(Duration::ZERO).unwrap();
        if let Progress::Counted { go_to } = progress
            && let Some((first, last)) = go_to
        {
            screen.show_rows(first.row, last.row).unwrap();
        }
    }
}

fn search(screen: &mut Screen, text: &str) {
    screen.start_search(&text.into(), Start::AtNewest).unwrap();
    finish(screen);
}

fn go(screen: &mut Screen, toward: Toward) {
    screen.go_to_match(None, toward);
    finish(screen);
}

/// The total and the chosen match.
fn found(screen: &mut Screen) -> (usize, Option<usize>) {
    let found = screen.frame().unwrap().found.unwrap();
    (found.total, found.current)
}

/// What is marked in each row, the chosen one in brackets.
fn marks(screen: &mut Screen) -> Vec<String> {
    let mut marks = Vec::new();
    for line in &screen.frame().unwrap().lines {
        let mut row = String::new();
        for found in &line.matches {
            let (start, end) = (found.columns.start, found.columns.end);
            row += &match found.current {
                true => format!("[{start}-{end}]"),
                false => format!("{start}-{end} "),
            };
        }
        marks.push(row.trim_end().to_owned());
    }
    marks
}

#[test]
fn finds_in_the_scrollback_from_the_newest() {
    let mut screen = screen(&count(1, 100));
    search(&mut screen, "7");
    // 7, 17 to 67, 70 to 79 with two in 77, 87 and 97.
    assert_eq!(found(&mut screen), (20, Some(1)));
    assert_eq!(marks(&mut screen), ["", "[1-2]", "", "", ""]);
    go(&mut screen, Toward::Older);
    assert_eq!(found(&mut screen), (20, Some(2)));
    assert_eq!(
        texts(&screen.frame().unwrap()),
        ["85", "86", "87", "88", "89"]
    );
    assert_eq!(marks(&mut screen), ["", "", "[1-2]", "", ""]);
}

#[test]
fn goes_around_both_ends() {
    let mut screen = screen(&count(1, 30));
    search(&mut screen, "2");
    assert_eq!(found(&mut screen), (13, Some(1)));
    go(&mut screen, Toward::Newer);
    assert_eq!(found(&mut screen), (13, Some(13)));
    assert_eq!(texts(&screen.frame().unwrap())[0], "1");
    go(&mut screen, Toward::Older);
    assert_eq!(found(&mut screen), (13, Some(1)));
}

#[test]
fn small_and_capital_letters_are_the_same_from_a_to_z() {
    let mut screen = screen("Error ERROR error\r\n\u{c9}t\u{e9} \u{e9}t\u{e9}");
    search(&mut screen, "eRRor");
    assert_eq!(found(&mut screen).0, 3);
    search(&mut screen, "\u{e9}T");
    assert_eq!(marks(&mut screen)[1], "[4-6]");
}

#[test]
fn finds_through_wrapped_lines() {
    let mut screen = screen("0123456789abcdefghijklmnopqrst");
    search(&mut screen, "ijkl");
    assert_eq!(found(&mut screen), (1, Some(1)));
    assert_eq!(marks(&mut screen), ["[18-20]", "[0-2]", "", "", ""]);
}

#[test]
fn finds_wide_characters_and_combined_marks() {
    let mut screen = screen("a\u{65e5}\u{672c} e\u{301}te\u{301} \u{1f600}!");
    search(&mut screen, "\u{65e5}\u{672c}");
    assert_eq!(marks(&mut screen)[0], "[1-5]");
    search(&mut screen, "\u{672c}");
    assert_eq!(marks(&mut screen)[0], "[3-5]");
    search(&mut screen, "e\u{301}t");
    assert_eq!(marks(&mut screen)[0], "[6-8]");
    search(&mut screen, "\u{1f600}");
    assert_eq!(marks(&mut screen)[0], "[10-12]");
}

#[test]
fn the_view_stays_when_the_match_is_in_it() {
    let mut screen = screen(&count(1, 100));
    screen.scroll(ScrollTo::Row(94.5)).unwrap();
    search(&mut screen, "97");
    assert_eq!(screen.frame().unwrap().scroll.top, 94.5);
}

#[test]
fn follows_new_output_without_moving() {
    let mut screen = screen(&count(1, 30));
    search(&mut screen, "3");
    assert_eq!(found(&mut screen), (4, Some(1)));
    go(&mut screen, Toward::Older);
    assert_eq!(marks(&mut screen)[2], "[1-2]");
    let top = screen.frame().unwrap().scroll.top;
    screen.write(b"\r\n33\r\n");
    // The marks are right before the next count.
    assert_eq!(marks(&mut screen)[2], "[1-2]");
    finish(&mut screen);
    // The same match is now the fourth: 33 has two.
    assert_eq!(found(&mut screen), (6, Some(4)));
    assert_eq!(marks(&mut screen)[2], "[1-2]");
    assert_eq!(screen.frame().unwrap().scroll.top, top);
}

#[test]
fn follows_a_new_size() {
    let mut screen = screen(&format!("{}\r\nthe quick brown fox jumps", count(1, 30)));
    search(&mut screen, "fox");
    assert_eq!(marks(&mut screen)[3], "[16-19]");
    screen.resize(&size(10, 5)).unwrap();
    finish(&mut screen);
    assert_eq!(found(&mut screen), (1, Some(1)));
    assert_eq!(marks(&mut screen)[3], "[6-9]");
}

#[test]
fn forgets_what_was_cleared() {
    let mut screen = screen(&count(1, 100));
    search(&mut screen, "1");
    let before = found(&mut screen).0;
    screen.write(b"\x1b[3J");
    finish(&mut screen);
    assert!(found(&mut screen).0 < before);
    screen.write(b"\x1b[2J\x1b[H");
    finish(&mut screen);
    assert_eq!(found(&mut screen), (0, None));
    screen.write(b"1");
    finish(&mut screen);
    assert_eq!(found(&mut screen), (1, Some(1)));
}

#[test]
fn follows_rows_that_leave_a_full_scrollback() {
    let mut screen = screen("");
    let mut log = String::new();
    for number in 0..2_000 {
        log += &format!("line {number}\r\n");
    }
    screen.write(log.as_bytes());
    search(&mut screen, "line");
    for _ in 0..100 {
        screen.write(log.as_bytes());
        screen.frame().unwrap();
        screen.search_more(Duration::from_micros(200)).unwrap();
    }
    finish(&mut screen);
    let rows = screen.frame().unwrap().scroll.total - 1;
    assert_eq!(found(&mut screen).0, rows as usize);
    assert!(rows < 200_000, "nothing left the scrollback");
}

#[test]
fn searches_the_screen_of_a_full_screen_program() {
    let mut screen = screen(&count(1, 30));
    search(&mut screen, "2");
    screen.write(b"\x1b[?1049h\x1b[HA 2 and 2");
    finish(&mut screen);
    assert_eq!(found(&mut screen), (2, Some(1)));
    assert_eq!(marks(&mut screen)[0], "2-3 [8-9]");
    screen.write(b"\x1b[?1049l");
    finish(&mut screen);
    assert_eq!(found(&mut screen).0, 13);
}

#[test]
fn an_empty_text_ends_the_search() {
    let mut screen = screen("one two");
    search(&mut screen, "o");
    assert_eq!(found(&mut screen).0, 2);
    search(&mut screen, "");
    let frame = screen.frame().unwrap();
    assert_eq!(frame.found, None);
    assert_eq!(marks(&mut screen)[0], "");
    assert_eq!(screen.search_due(), None);
}

#[test]
fn starts_from_the_selected_text() {
    let mut screen = screen(&count(1, 30));
    screen.scroll(ScrollTo::Row(5.0)).unwrap();
    // The 7, in the second row of the view.
    let at = |x| crate::Position { x, y: 1.5 };
    screen
        .press(at(0.1), Default::default(), Duration::ZERO)
        .unwrap();
    screen.drag(at(0.9), false).unwrap();
    // It is still found from there.
    screen.scroll(ScrollTo::Row(15.0)).unwrap();
    screen.search_from_selection(&"7".into()).unwrap();
    finish(&mut screen);
    assert_eq!(found(&mut screen), (3, Some(3)));
    let (frame, marks) = (screen.frame().unwrap(), marks(&mut screen));
    let row = marks.iter().position(|marks| marks == "[0-1]").unwrap();
    assert_eq!(texts(&frame)[row], "7");
}
