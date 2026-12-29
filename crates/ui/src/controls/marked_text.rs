//! Text with the words of a search on a colored background.

use crate::Theme;
use gpui::{App, HighlightStyle, SharedString, StyledText};
use std::ops::Range;

pub fn marked_text(text: impl Into<SharedString>, search: &str, cx: &App) -> StyledText {
    let text = text.into();
    let surfaces = &Theme::get(cx).surfaces;
    let style = HighlightStyle {
        background_color: Some(surfaces.match_current),
        color: Some(surfaces.on_match_current),
        ..Default::default()
    };
    let marks = marks(&text, search).into_iter().map(|mark| (mark, style));
    StyledText::new(text).with_highlights(marks)
}

/// Where the words are, in order and without overlap.
fn marks(text: &str, search: &str) -> Vec<Range<usize>> {
    // A letter that changes its length would move the marks.
    let is_same_length = |letter: char| {
        let lower = letter.to_lowercase().map(char::len_utf8);
        lower.sum::<usize>() == letter.len_utf8()
    };
    if !text.chars().all(is_same_length) {
        return Vec::new();
    }
    let lower = text.to_lowercase();
    let mut found = Vec::new();
    for word in search.to_lowercase().split_whitespace() {
        let places = lower.match_indices(word);
        found.extend(places.map(|(start, word)| start..start + word.len()));
    }
    found.sort_by_key(|mark| mark.start);
    let mut marks: Vec<Range<usize>> = Vec::new();
    for mark in found {
        match marks.last_mut() {
            Some(last) if mark.start <= last.end => last.end = last.end.max(mark.end),
            _ => marks.push(mark),
        }
    }
    marks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_is_marked_once() {
        assert_eq!(marks("Window transparency", "tran win"), [0..3, 7..11]);
        assert_eq!(marks("Tabs, tabs", "TABS ab"), [0..4, 6..10]);
        assert!(marks("Tabs", "").is_empty());
        assert!(marks("İstanbul", "stan").is_empty());
    }

    #[test]
    fn letters_that_change_their_length_are_not_cut() {
        // One letter longer in lower case, and one shorter.
        assert!(marks("İẞab", "ab").is_empty());
    }
}
