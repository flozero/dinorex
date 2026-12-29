use std::time::Duration;

use super::*;
use crate::selection::Press;
use crate::*;

const PLAIN: Press = Press {
    extend: false,
    block: false,
};

fn at(x: f64, y: f64) -> Position {
    Position { x, y }
}

fn seconds(seconds: f64) -> Duration {
    Duration::from_secs_f64(seconds)
}

fn text(screen: &Screen) -> String {
    screen.selected_text().unwrap().unwrap_or_default()
}

/// Presses, drags and releases.
fn drag(screen: &mut Screen, from: Position, to: Position, press: Press) -> String {
    screen.press(from, press, seconds(0.0)).unwrap();
    screen.drag(to, press.block).unwrap();
    screen.release(to).unwrap();
    text(screen)
}

#[test]
fn a_cell_counts_from_60_percent() {
    let select = |from, to| drag(&mut screen("abcdef"), at(from, 0.5), at(to, 0.5), PLAIN);
    assert_eq!(select(1.1, 3.7), "bcd");
    assert_eq!(select(1.1, 3.5), "bc");
    assert_eq!(select(1.7, 3.7), "cd");
    assert_eq!(select(3.7, 1.1), "bcd");
    assert_eq!(select(1.1, 1.5), "");
    assert_eq!(select(1.1, 1.7), "b");
    // Outside, on the left and on the right.
    assert_eq!(select(2.1, -5.0), "ab");
    assert_eq!(select(4.1, 99.0), "ef");
}

#[test]
fn a_frame_says_which_columns_are_selected() {
    let mut screen = screen("abcdef\r\nghi\r\njkl");
    drag(&mut screen, at(3.1, 0.5), at(1.9, 2.5), PLAIN);
    let frame = screen.frame().unwrap();
    assert!(frame.has_selection);
    assert_eq!(frame.lines[0].selected, Some(3..20));
    assert_eq!(frame.lines[2].selected, Some(0..2));
    assert_eq!(frame.lines[3].selected, None);
    assert_eq!(text(&screen), "def\nghi\njk");
}

#[test]
fn alt_selects_a_block() {
    let mut screen = screen("abcd\r\nefgh\r\nijkl");
    let block = Press {
        block: true,
        ..PLAIN
    };
    assert_eq!(
        drag(&mut screen, at(1.1, 0.5), at(2.9, 2.5), block),
        "bc\nfg\njk"
    );
}

#[test]
fn two_presses_select_a_word_and_three_a_line() {
    let mut screen = screen("one two three");
    for (time, expected) in [(0.0, ""), (0.2, "two"), (0.4, "one two three")] {
        screen.press(at(5.5, 0.5), PLAIN, seconds(time)).unwrap();
        screen.release(at(5.5, 0.5)).unwrap();
        assert_eq!(text(&screen), expected);
    }
    // Too late, then too far.
    screen.press(at(5.5, 0.5), PLAIN, seconds(3.0)).unwrap();
    assert_eq!(text(&screen), "");
    screen.press(at(9.5, 0.5), PLAIN, seconds(3.1)).unwrap();
    assert_eq!(text(&screen), "");
}

#[test]
fn a_drag_after_two_presses_adds_words() {
    let mut screen = screen("one two three");
    screen.press(at(5.5, 0.5), PLAIN, seconds(0.0)).unwrap();
    screen.press(at(5.5, 0.5), PLAIN, seconds(0.1)).unwrap();
    screen.drag(at(9.5, 0.5), false).unwrap();
    assert_eq!(text(&screen), "two three");
}

#[test]
fn two_presses_on_an_address_select_all_of_it() {
    let mut screen = screen("see https://example.com/a-b?c now");
    for time in [0.0, 0.1] {
        screen.press(at(6.5, 0.5), PLAIN, seconds(time)).unwrap();
    }
    assert_eq!(text(&screen), "https://example.com/a-b?c");
}

#[test]
fn shift_moves_the_end_of_the_selection() {
    let mut screen = screen("abcdef\r\nghijkl");
    let extend = Press {
        extend: true,
        ..PLAIN
    };
    // Nothing to extend yet: an ordinary press.
    screen.press(at(1.1, 0.5), extend, seconds(0.0)).unwrap();
    screen.drag(at(2.9, 0.5), false).unwrap();
    screen.release(at(2.9, 0.5)).unwrap();
    assert_eq!(text(&screen), "bc");
    screen.press(at(2.9, 1.5), extend, seconds(2.0)).unwrap();
    assert_eq!(text(&screen), "bcdef\nghi");
    screen.drag(at(0.9, 1.5), false).unwrap();
    assert_eq!(text(&screen), "bcdef\ng");
}

#[test]
fn copied_text_has_no_wraps_and_no_spaces_at_the_end() {
    let mut screen = screen("abcdefghijklmnopqrstuvwxyz   \r\nend  ");
    screen.select_all().unwrap();
    assert_eq!(text(&screen), "abcdefghijklmnopqrstuvwxyz\nend");
}

#[test]
fn a_selection_stays_on_its_text_until_typing() {
    let mut screen = screen("abc def");
    drag(&mut screen, at(0.1, 0.5), at(2.9, 0.5), PLAIN);
    screen.write(count(1, 30).as_bytes());
    assert_eq!(text(&screen), "abc");
    screen.typed().unwrap();
    assert_eq!(text(&screen), "");
    assert!(!screen.frame().unwrap().has_selection);
}

#[test]
fn a_drag_outside_scrolls_until_it_comes_back() {
    let mut screen = screen(&count(1, 30));
    screen.press(at(1.9, 0.5), PLAIN, seconds(0.0)).unwrap();
    screen.drag(at(0.1, 2.5), false).unwrap();
    assert!(!screen.wants_selection_scroll());
    // The last pixel of the window is enough.
    screen.drag(at(0.1, 0.05), false).unwrap();
    assert!(screen.wants_selection_scroll());
    for _ in 0..3 {
        screen.scroll_selection().unwrap();
    }
    assert_eq!(texts(&screen.frame().unwrap())[0], "23");
    assert_eq!(text(&screen), "23\n24\n25\n26");
    screen.drag(at(0.1, 4.98), false).unwrap();
    assert!(screen.wants_selection_scroll());
    screen.scroll_selection().unwrap();
    assert_eq!(texts(&screen.frame().unwrap())[0], "24");
    screen.release(at(0.1, 9.0)).unwrap();
    assert!(!screen.wants_selection_scroll());
}

#[test]
fn a_view_between_two_rows_selects_what_is_under_the_pointer() {
    let mut screen = screen(&count(10, 40));
    screen.scroll(ScrollTo::Row(3.5)).unwrap();
    // The first half row is 13, then comes 14.
    drag(&mut screen, at(0.1, 0.6), at(1.9, 0.6), PLAIN);
    assert_eq!(text(&screen), "14");
}
