use super::*;
use crate::ScrollTo;
use crate::place::Toward;

/// Commands with four rows of output each, in a shell that marks its prompts.
pub(super) fn commands(first: u32, last: u32) -> String {
    let mut output = String::new();
    for number in first..=last {
        output += &format!("\x1b]133;A\x07$ \x1b]133;B\x07run {number}\x1b]133;C\x07\r\n");
        output += "a\r\nb\r\nc\r\nd\r\n\x1b]133;D;0\x07";
    }
    output + "\x1b]133;A\x07$ \x1b]133;B\x07"
}

fn first_row(screen: &mut Screen) -> String {
    texts(&screen.frame().unwrap())[0].to_owned()
}

#[test]
fn jumps_from_prompt_to_prompt() {
    let mut screen = screen(&commands(1, 4));
    let mut seen = Vec::new();
    for _ in 0..5 {
        screen.jump_to_prompt(Toward::Older).unwrap();
        seen.push(first_row(&mut screen));
    }
    // The view is as high as a command and its output, so it starts at the fourth.
    assert_eq!(
        seen,
        ["$ run 4", "$ run 3", "$ run 2", "$ run 1", "$ run 1"]
    );
    screen.jump_to_prompt(Toward::Newer).unwrap();
    assert_eq!(first_row(&mut screen), "$ run 2");
    for _ in 0..4 {
        screen.jump_to_prompt(Toward::Newer).unwrap();
    }
    assert!(screen.frame().unwrap().scroll.at_bottom());
}

#[test]
fn a_prompt_cut_by_the_edge_is_above_the_view() {
    let mut screen = screen(&commands(1, 4));
    screen.scroll(ScrollTo::Row(5.5)).unwrap();
    screen.jump_to_prompt(Toward::Older).unwrap();
    assert_eq!(first_row(&mut screen), "$ run 2");
    screen.scroll(ScrollTo::Row(5.5)).unwrap();
    screen.jump_to_prompt(Toward::Newer).unwrap();
    assert_eq!(first_row(&mut screen), "$ run 3");
}

#[test]
fn a_prompt_of_two_rows_is_one_prompt() {
    let long = "\x1b]133;A\x07a long prompt that wraps $ \x1b]133;B\x07ls\x1b]133;C\x07\r\n";
    let mut screen = screen(&format!("top\r\n{long}{}", count(1, 9)));
    screen.jump_to_prompt(Toward::Older).unwrap();
    assert_eq!(first_row(&mut screen), "a long prompt that w");
}

#[test]
fn without_marks_the_view_stays() {
    let mut screen = screen(&count(1, 30));
    screen.scroll(ScrollTo::Row(3.0)).unwrap();
    screen.jump_to_prompt(Toward::Older).unwrap();
    screen.jump_to_prompt(Toward::Newer).unwrap();
    assert_eq!(first_row(&mut screen), "4");
}
