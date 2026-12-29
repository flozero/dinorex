use std::time::Duration;

use super::prompts::commands;
use super::*;
use crate::copy::{CopyAction, CopyMode};
use crate::place::Toward;
use crate::search::{Progress, Start};
use crate::{CharacterSearch, Motion, ScrollTo, Selecting};

struct Setup(CopyMode);

/// Copy mode on this output, with the cursor at the top left of the scrollback.
fn copy(output: &str) -> Setup {
    let mut setup = Setup(CopyMode::new(&screen(output)).unwrap());
    setup.go(Motion::HistoryTop);
    setup
}

impl Setup {
    fn go(&mut self, motion: Motion) -> (u32, u16) {
        self.act(motion, None, false)
    }

    fn times(&mut self, motion: Motion, count: u32) -> (u32, u16) {
        self.act(motion, Some(count), false)
    }

    fn select(&mut self, motion: Motion) -> String {
        self.act(motion, None, true);
        self.selected()
    }

    /// Where the cursor is then, counted from 1.
    fn act(&mut self, motion: Motion, count: Option<u32>, select: bool) -> (u32, u16) {
        let go = CopyAction::Go {
            motion,
            count,
            select,
        };
        self.0.act(go).unwrap();
        self.cursor()
    }

    fn start(&mut self, selecting: Selecting) {
        self.0.act(CopyAction::Select(selecting)).unwrap();
    }

    fn cursor(&mut self) -> (u32, u16) {
        let copying = self.0.frame().unwrap().copying.unwrap();
        (copying.line, copying.column)
    }

    fn selected(&self) -> String {
        self.0.screen.selected_text().unwrap().unwrap_or_default()
    }

    /// All the places of a motion until it stands still.
    fn walk(&mut self, motion: Motion) -> Vec<(u32, u16)> {
        let mut places = Vec::new();
        let mut before = self.cursor();
        loop {
            let place = self.go(motion);
            if place == before {
                return places;
            }
            places.push(place);
            before = place;
        }
    }

    fn top(&mut self) -> f64 {
        self.0.frame().unwrap().scroll.top
    }
}

fn character(character: char, forward: bool, till: bool) -> CharacterSearch {
    CharacterSearch {
        character,
        forward,
        till,
        again: false,
    }
}

#[test]
fn starts_at_the_cursor_of_the_program() {
    let mut live = screen(&format!("{}\r\n$ ls", count(1, 30)));
    let mut copy = Setup(CopyMode::new(&live).unwrap());
    // On the last character: there is none under the program's cursor.
    assert_eq!(copy.cursor(), (31, 4));
    live.scroll(ScrollTo::Row(10.0)).unwrap();
    let mut copy = Setup(CopyMode::new(&live).unwrap());
    assert_eq!((copy.cursor(), copy.top()), ((15, 1), 10.0));
}

#[test]
fn left_and_right_stay_in_the_line() {
    let mut copy = copy("abc\r\ndef");
    assert_eq!(copy.walk(Motion::Right), [(1, 2), (1, 3)]);
    assert_eq!(copy.times(Motion::Left, 2), (1, 1));
    assert_eq!(copy.go(Motion::Left), (1, 1));
}

#[test]
fn left_and_right_go_over_wide_characters_and_wraps() {
    let mut copy = copy("\u{65e5}\u{672c}e\u{301}x 7890123456789012");
    assert_eq!(copy.go(Motion::Right), (1, 3));
    assert_eq!(copy.go(Motion::Right), (1, 5));
    assert_eq!(copy.go(Motion::Right), (1, 6));
    assert_eq!(copy.go(Motion::LineEnd), (2, 3));
    assert_eq!(copy.times(Motion::Left, 3), (1, 20));
    assert_eq!(copy.go(Motion::LineStart), (1, 1));
}

#[test]
fn up_and_down_keep_the_column() {
    let mut copy = copy("abcdef\r\nab\r\n\r\nabcdef");
    copy.times(Motion::Right, 4);
    assert_eq!(copy.walk(Motion::Down), [(2, 2), (3, 1), (4, 5)]);
    assert_eq!(copy.times(Motion::Up, 3), (1, 5));
    copy.go(Motion::LineEnd);
    assert_eq!(copy.go(Motion::Down), (2, 2));
    assert_eq!(copy.times(Motion::Down, 2), (4, 6));
}

#[test]
fn words() {
    let text = "one, two-x\r\n\r\n  end";
    let mut copy = copy(text);
    let starts = [(1, 4), (1, 6), (1, 9), (1, 10), (2, 1), (3, 3)];
    // Then the end of the last word.
    let forward = copy.walk(Motion::WordForward);
    assert_eq!(forward[..6], starts);
    assert_eq!(forward[6..], [(3, 5)]);
    assert_eq!(copy.go(Motion::WordBackward), (3, 3));
    let backward = copy.walk(Motion::WordBackward);
    assert_eq!(backward, [(2, 1), (1, 10), (1, 9), (1, 6), (1, 4), (1, 1)]);
    let ends = [(1, 3), (1, 4), (1, 8), (1, 9), (1, 10), (3, 5)];
    assert_eq!(copy.walk(Motion::WordEnd), ends);
}

#[test]
fn big_words() {
    let mut copy = copy("one, two-x\r\n\r\n  end");
    let forward = copy.walk(Motion::BigWordForward);
    assert_eq!(forward, [(1, 6), (2, 1), (3, 3), (3, 5)]);
    let backward = copy.walk(Motion::BigWordBackward);
    assert_eq!(backward, [(3, 3), (2, 1), (1, 6), (1, 1)]);
    let ends = [(1, 4), (1, 10), (3, 5)];
    assert_eq!(copy.walk(Motion::BigWordEnd), ends);
}

#[test]
fn a_word_goes_on_in_the_next_row() {
    let mut copy = copy("0123456789 abcdefghijklmnop end");
    assert_eq!(copy.go(Motion::WordForward), (1, 12));
    assert_eq!(copy.go(Motion::WordEnd), (2, 7));
    assert_eq!(copy.go(Motion::WordForward), (2, 9));
    assert_eq!(copy.go(Motion::WordBackward), (1, 12));
}

#[test]
fn ends_of_a_line() {
    let mut copy = copy("  text  \r\nx");
    assert_eq!(copy.go(Motion::LineEnd), (1, 6));
    assert_eq!(copy.go(Motion::LineFirstNonBlank), (1, 3));
    assert_eq!(copy.go(Motion::LineStart), (1, 1));
}

#[test]
fn places_of_the_screen() {
    let mut copy = copy(&count(1, 30));
    copy.0.scroll(ScrollTo::Row(10.0)).unwrap();
    assert_eq!(copy.go(Motion::ScreenTop), (11, 1));
    assert_eq!(copy.go(Motion::ScreenMiddle), (13, 1));
    assert_eq!(copy.go(Motion::ScreenBottom), (15, 1));
    assert_eq!(copy.times(Motion::ScreenTop, 2), (12, 1));
    assert_eq!(copy.times(Motion::ScreenBottom, 2), (14, 1));
    assert_eq!(copy.top(), 10.0);
}

#[test]
fn pages_move_the_view_and_the_cursor() {
    let mut copy = copy(&count(1, 30));
    copy.times(Motion::Down, 2);
    assert_eq!((copy.go(Motion::PageDown), copy.top()), ((8, 1), 5.0));
    assert_eq!(
        (copy.times(Motion::PageDown, 2), copy.top()),
        ((18, 1), 15.0)
    );
    assert_eq!((copy.go(Motion::PageUp), copy.top()), ((13, 1), 10.0));
    assert_eq!(copy.times(Motion::HalfPageDown, 2), (18, 1));
    assert_eq!(copy.times(Motion::HalfPageUp, 2), (13, 1));
    // The view is at its end, the cursor goes on.
    assert_eq!(
        (copy.times(Motion::PageDown, 9), copy.top()),
        ((30, 1), 25.0)
    );
    assert_eq!((copy.times(Motion::PageUp, 9), copy.top()), ((1, 1), 0.0));
}

#[test]
fn scrolling_leaves_the_cursor_on_its_text() {
    let mut copy = copy(&count(1, 30));
    copy.times(Motion::Down, 2);
    assert_eq!((copy.go(Motion::ScrollDown), copy.top()), ((3, 1), 1.0));
    assert_eq!(
        (copy.times(Motion::ScrollDown, 3), copy.top()),
        ((5, 1), 4.0)
    );
    assert_eq!((copy.times(Motion::ScrollUp, 2), copy.top()), ((5, 1), 2.0));
}

#[test]
fn ends_of_the_history() {
    let mut copy = copy(&count(1, 30));
    assert_eq!(
        (copy.go(Motion::HistoryBottom), copy.top()),
        ((30, 1), 25.0)
    );
    assert_eq!((copy.go(Motion::HistoryTop), copy.top()), ((1, 1), 0.0));
    assert_eq!(copy.times(Motion::HistoryBottom, 12), (12, 1));
    assert_eq!(copy.times(Motion::HistoryTop, 7), (7, 1));
}

#[test]
fn the_empty_rows_below_the_text_are_out_of_reach() {
    let mut copy = copy("one\r\ntwo");
    assert_eq!(copy.go(Motion::HistoryBottom), (2, 1));
    assert_eq!(copy.go(Motion::Down), (2, 1));
    assert_eq!(copy.go(Motion::ScreenBottom), (2, 1));
    assert_eq!(copy.go(Motion::PageDown), (2, 1));
}

#[test]
fn paragraphs() {
    let mut copy = copy("a\r\nb\r\n\r\n\r\nc\r\nd\r\n\r\nend");
    let forward = copy.walk(Motion::ParagraphForward);
    assert_eq!(forward, [(3, 1), (7, 1), (8, 3)]);
    let backward = copy.walk(Motion::ParagraphBackward);
    assert_eq!(backward, [(7, 1), (4, 1), (1, 1)]);
}

#[test]
fn matching_brackets() {
    let mut copy = copy("f(a[0], (b))\r\n{\r\n  ()\r\n}");
    assert_eq!(copy.go(Motion::MatchingBracket), (1, 12));
    assert_eq!(copy.go(Motion::MatchingBracket), (1, 2));
    copy.times(Motion::Right, 2);
    assert_eq!(copy.go(Motion::MatchingBracket), (1, 6));
    copy.times(Motion::HistoryTop, 2);
    assert_eq!(copy.go(Motion::MatchingBracket), (4, 1));
    assert_eq!(copy.go(Motion::MatchingBracket), (2, 1));
}

#[test]
fn characters_in_the_line() {
    let mut copy = copy("a.b.c.d\r\n.");
    let find = |forward, till| Motion::Character(character('.', forward, till));
    let again = |forward, till| {
        let search = character('.', forward, till);
        Motion::Character(CharacterSearch {
            again: true,
            ..search
        })
    };
    assert_eq!(copy.go(find(true, false)), (1, 2));
    assert_eq!(copy.times(find(true, false), 2), (1, 6));
    assert_eq!(copy.go(find(true, false)), (1, 6));
    assert_eq!(copy.go(find(false, true)), (1, 5));
    assert_eq!(copy.go(again(false, true)), (1, 3));
    copy.go(Motion::LineStart);
    copy.go(Motion::Right);
    assert_eq!(copy.go(find(true, true)), (1, 3));
    assert_eq!(copy.go(find(true, true)), (1, 3));
    assert_eq!(copy.go(again(true, true)), (1, 5));
}

#[test]
fn prompts() {
    let mut copy = copy(&commands(1, 3));
    copy.go(Motion::HistoryBottom);
    assert_eq!(copy.go(Motion::PreviousPrompt), (11, 1));
    assert_eq!(copy.go(Motion::PreviousPrompt), (6, 1));
    assert_eq!(copy.times(Motion::NextPrompt, 2), (16, 1));
}

#[test]
fn selects_characters() {
    let mut copy = copy("one two\r\nthree");
    copy.start(Selecting::Characters);
    assert_eq!(copy.selected(), "o");
    copy.go(Motion::WordEnd);
    assert_eq!(copy.selected(), "one");
    copy.go(Motion::Down);
    assert_eq!(copy.selected(), "one two\nthr");
    copy.0.act(CopyAction::SwapEnds).unwrap();
    assert_eq!(copy.cursor(), (1, 1));
    copy.times(Motion::Right, 4);
    assert_eq!(copy.selected(), "two\nthr");
    copy.start(Selecting::Characters);
    assert_eq!(copy.selected(), "");
}

#[test]
fn selects_backwards() {
    let mut copy = copy("one two\r\nthree");
    copy.go(Motion::HistoryBottom);
    copy.start(Selecting::Characters);
    copy.go(Motion::WordBackward);
    assert_eq!(copy.selected(), "two\nt");
}

#[test]
fn selects_whole_lines_with_their_wraps() {
    let mut copy = copy("first\r\n0123456789012345678901234\r\nlast");
    copy.times(Motion::Down, 2);
    copy.start(Selecting::Lines);
    assert_eq!(copy.selected(), "0123456789012345678901234");
    copy.times(Motion::Up, 2);
    assert_eq!(copy.selected(), "first\n0123456789012345678901234");
    // Another kind keeps the start.
    copy.start(Selecting::Characters);
    assert_eq!(copy.selected(), "first\n012345678901234567890");
}

#[test]
fn selects_a_block() {
    let mut copy = copy("abcd\r\nefgh\r\nijkl");
    copy.go(Motion::Right);
    copy.start(Selecting::Block);
    copy.times(Motion::Down, 2);
    copy.go(Motion::Right);
    assert_eq!(copy.selected(), "bc\nfg\njk");
    let frame = copy.0.frame().unwrap();
    assert_eq!(frame.copying.unwrap().selecting, Some(Selecting::Block));
    assert_eq!(frame.lines[1].selected, Some(1..3));
}

#[test]
fn a_motion_with_shift_selects_and_one_without_ends_it() {
    let mut copy = copy("one two three");
    assert_eq!(copy.select(Motion::Right), "on");
    assert_eq!(copy.select(Motion::WordForward), "one t");
    copy.go(Motion::Right);
    assert_eq!(copy.selected(), "");
    // The one that a key started goes on.
    copy.start(Selecting::Characters);
    copy.go(Motion::Right);
    assert_eq!(copy.selected(), "wo");
    assert_eq!(copy.select(Motion::LineEnd), "wo three");
}

#[test]
fn selects_to_the_end_of_the_line() {
    let mut copy = copy("one two  \r\n\r\nx");
    copy.go(Motion::WordForward);
    copy.0.act(CopyAction::SelectLineEnd).unwrap();
    assert_eq!(copy.selected(), "two");
    copy.go(Motion::Down);
    copy.0.act(CopyAction::SelectLineEnd).unwrap();
    assert_eq!(copy.selected(), "");
}

#[test]
fn a_new_size_keeps_the_cursor_on_its_text() {
    let mut copy = copy(&format!("0123456789abcdefghij\r\n{}", count(1, 9)));
    copy.times(Motion::Right, 15);
    copy.start(Selecting::Characters);
    copy.times(Motion::Right, 2);
    assert_eq!(copy.selected(), "fgh");
    copy.0.resize(&size(10, 5)).unwrap();
    assert_eq!((copy.cursor(), copy.selected()), ((2, 8), "fgh".into()));
}

/// Goes to a match as the thread does.
fn search(copy: &mut Setup, text: &str, toward: Toward) -> (u32, u16) {
    copy.0.search(&text.into()).unwrap();
    copy.0.go_to_match(toward);
    while copy.0.screen.search_due().is_some() {
        let progress = copy.0.screen.search_more(Duration::ZERO).unwrap();
        if let Progress::Counted { go_to: Some(found) } = progress {
            copy.0.arrive(found).unwrap();
        }
    }
    copy.cursor()
}

#[test]
fn searches_from_the_cursor() {
    let mut copy = copy("a x b x\r\nx\r\nc");
    copy.go(Motion::HistoryBottom);
    assert_eq!(search(&mut copy, "x", Toward::Older), (2, 1));
    assert_eq!(search(&mut copy, "x", Toward::Older), (1, 7));
    assert_eq!(search(&mut copy, "x", Toward::Newer), (2, 1));
    assert_eq!(search(&mut copy, "x", Toward::Newer), (1, 3));
    copy.start(Selecting::Characters);
    assert_eq!(search(&mut copy, "b", Toward::Newer), (1, 5));
    assert_eq!(copy.selected(), "x b");
}

#[test]
fn a_search_only_marks_until_the_user_goes() {
    let mut live = screen(&count(1, 30));
    live.start_search(&"1".into(), Start::AtNewest).unwrap();
    let mut copy = Setup(CopyMode::new(&live).unwrap());
    copy.0.search(&"2".into()).unwrap();
    while copy.0.screen.search_due().is_some() {
        copy.0.screen.search_more(Duration::ZERO).unwrap();
    }
    let found = copy.0.frame().unwrap().found.unwrap();
    assert_eq!((found.total, found.current), (13, None));
    assert_eq!(copy.cursor(), (30, 2));
}

#[test]
fn a_full_screen_program_stands_still_too() {
    let mut live = screen(&format!(
        "{}\x1b[?1049h\x1b[?1003h\x1b[Hone\r\ntwo",
        count(1, 30)
    ));
    let mut copy = Setup(CopyMode::new(&live).unwrap());
    live.write(b"\x1b[2J\x1b[Hother");
    let frame = copy.0.frame().unwrap();
    assert_eq!(texts(&frame)[..2], ["one", "two"]);
    assert_eq!(frame.modes.mouse, crate::MouseReports::None);
    assert_eq!(copy.go(Motion::HistoryTop), (1, 1));
}
