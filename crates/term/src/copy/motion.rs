//! Where each motion of copy mode goes, as in Vim.

use std::rc::Rc;

use super::text::{Line, Text};
use crate::Result;
use crate::place::{Place, Toward};
use crate::prompts::next_prompt;

/// How far to look for the other bracket, in rows. The whole scrollback could take a second.
const BRACKET_ROWS: u32 = 5_000;
const BRACKETS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];

/// What moves the cursor of copy mode. The names are the ones of Rex.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    WordForward,
    WordBackward,
    WordEnd,
    /// The words of the big motions only end at a space.
    BigWordForward,
    BigWordBackward,
    BigWordEnd,
    LineStart,
    LineFirstNonBlank,
    LineEnd,
    /// With a count: that many rows from the edge.
    ScreenTop,
    ScreenMiddle,
    ScreenBottom,
    HalfPageUp,
    HalfPageDown,
    PageUp,
    PageDown,
    /// Moves the view by a row. The cursor stays on its text while it is in view.
    ScrollUp,
    ScrollDown,
    /// With a count: to the row with that number.
    HistoryTop,
    HistoryBottom,
    /// To the next blank line.
    ParagraphBackward,
    ParagraphForward,
    MatchingBracket,
    Character(CharacterSearch),
    PreviousPrompt,
    NextPrompt,
}

/// Looks for a character in the line of the cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CharacterSearch {
    pub character: char,
    pub forward: bool,
    /// Stop one character before it.
    pub till: bool,
    /// It repeats the last one: do not stay before the same character.
    pub again: bool,
}

/// A character of the text, or an empty line.
#[derive(Clone)]
struct Spot {
    line: Rc<Line>,
    index: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Blank,
    Word,
    Sign,
}

impl Spot {
    fn at(text: &Text, place: Place) -> Result<Self> {
        let line = text.line(place.row)?;
        let index = line.index_at(place);
        Ok(Spot { line, index })
    }

    fn place(&self) -> Place {
        self.line.place(self.index)
    }

    fn character(&self) -> char {
        self.line.character(self.index)
    }

    fn class(&self, big: bool) -> Class {
        let character = self.character();
        if character.is_whitespace() {
            Class::Blank
        } else if big || character.is_alphanumeric() || character == '_' {
            Class::Word
        } else {
            Class::Sign
        }
    }

    /// The next character. An empty line counts as one.
    fn next(&self, text: &Text) -> Result<Option<Self>> {
        if self.index + 1 < self.line.cells.len() {
            let line = self.line.clone();
            let index = self.index + 1;
            return Ok(Some(Spot { line, index }));
        }
        let line = text.next_line(&self.line)?;
        Ok(line.map(|line| Spot { line, index: 0 }))
    }

    fn previous(&self, text: &Text) -> Result<Option<Self>> {
        if self.index > 0 {
            let line = self.line.clone();
            let index = self.index - 1;
            return Ok(Some(Spot { line, index }));
        }
        let line = text.previous_line(&self.line)?;
        Ok(line.map(|line| Spot {
            index: line.cells.len().saturating_sub(1),
            line,
        }))
    }
}

/// Repeats a motion until it stands still.
fn repeat(from: Place, count: u32, step: impl Fn(Place) -> Result<Place>) -> Result<Place> {
    let mut at = from;
    for _ in 0..count {
        let next = step(at)?;
        if next == at {
            break;
        }
        at = next;
    }
    Ok(at)
}

pub(super) fn words(text: &Text, from: Place, motion: Motion, count: u32) -> Result<Place> {
    repeat(from, count, |at| match motion {
        Motion::WordForward => word_forward(text, at, false),
        Motion::BigWordForward => word_forward(text, at, true),
        Motion::WordBackward => word_backward(text, at, false),
        Motion::BigWordBackward => word_backward(text, at, true),
        Motion::BigWordEnd => word_end(text, at, true),
        _ => word_end(text, at, false),
    })
}

fn word_forward(text: &Text, from: Place, big: bool) -> Result<Place> {
    let mut at = Spot::at(text, from)?;
    let class = at.class(big);
    let mut left = false;
    while let Some(next) = at.next(text)? {
        let same_line = next.line.first_row == at.line.first_row;
        at = next;
        left |= !same_line || at.class(big) != class;
        if at.line.is_blank() || left && at.class(big) != Class::Blank {
            return Ok(at.place());
        }
    }
    Ok(at.place())
}

fn word_backward(text: &Text, from: Place, big: bool) -> Result<Place> {
    let mut at = Spot::at(text, from)?;
    loop {
        let Some(previous) = at.previous(text)? else {
            return Ok(at.place());
        };
        at = previous;
        if at.line.is_blank() {
            return Ok(at.place());
        }
        if at.class(big) != Class::Blank {
            break;
        }
    }
    let class = at.class(big);
    while at.index > 0 {
        let before = Spot {
            line: at.line.clone(),
            index: at.index - 1,
        };
        if before.class(big) != class {
            break;
        }
        at = before;
    }
    Ok(at.place())
}

fn word_end(text: &Text, from: Place, big: bool) -> Result<Place> {
    let start = Spot::at(text, from)?;
    let mut at = start.clone();
    loop {
        let Some(next) = at.next(text)? else {
            return Ok(from);
        };
        at = next;
        if at.class(big) != Class::Blank {
            break;
        }
    }
    let class = at.class(big);
    while at.index + 1 < at.line.cells.len() {
        let next = Spot {
            line: at.line.clone(),
            index: at.index + 1,
        };
        if next.class(big) != class {
            break;
        }
        at = next;
    }
    Ok(at.place())
}

/// Motions that stay in the line of the cursor.
pub(super) fn in_line(text: &Text, from: Place, motion: Motion, count: u32) -> Result<Place> {
    let line = text.line(from.row)?;
    let at = line.index_at(from);
    let last = line.cells.len().saturating_sub(1);
    let count = count as usize;
    let index = match motion {
        Motion::Left => at.saturating_sub(count),
        Motion::Right => (at + count).min(last),
        Motion::LineFirstNonBlank => {
            let mut characters = line.cells.iter().map(|(_, character)| character);
            characters.position(|c| !c.is_whitespace()).unwrap_or(0)
        }
        Motion::LineEnd => last,
        Motion::Character(search) => find(&line, at, search, count).unwrap_or(at),
        _ => 0,
    };
    Ok(line.place(index))
}

fn find(line: &Line, at: usize, search: CharacterSearch, count: usize) -> Option<usize> {
    let is_it = |index: &usize| line.character(*index) == search.character;
    let nth = count.max(1) - 1;
    // Just before the character, `till` again would not move.
    let skip = usize::from(search.till && search.again);
    let till = usize::from(search.till);
    if search.forward {
        let found = (at + 1 + skip..line.cells.len()).filter(is_it).nth(nth)?;
        Some(found - till)
    } else {
        let found = (0..at.saturating_sub(skip)).rev().filter(is_it).nth(nth)?;
        Some(found + till)
    }
}

/// The blank line after or before the paragraph, or the end of the text.
pub(super) fn paragraph(text: &Text, from: Place, toward: Toward, count: u32) -> Result<Place> {
    repeat(from, count, |at| {
        let mut line = text.line(at.row)?;
        let mut in_paragraph = !line.is_blank();
        loop {
            let next = match toward {
                Toward::Older => text.previous_line(&line)?,
                Toward::Newer => text.next_line(&line)?,
            };
            let Some(next) = next else {
                return Ok(match toward {
                    Toward::Older => line.start(),
                    Toward::Newer => line.place(usize::MAX),
                });
            };
            line = next;
            if in_paragraph && line.is_blank() {
                return Ok(line.start());
            }
            in_paragraph |= !line.is_blank();
        }
    })
}

/// The other bracket of the first one from the cursor on in its line.
pub(super) fn bracket(text: &Text, from: Place) -> Result<Place> {
    let mut at = Spot::at(text, from)?;
    let is_bracket = |character: char| {
        let mut brackets = BRACKETS.iter();
        brackets.find(|(open, close)| [*open, *close].contains(&character))
    };
    let (open, close) = loop {
        if let Some(pair) = is_bracket(at.character()) {
            break *pair;
        }
        at.index += 1;
        if at.index >= at.line.cells.len() {
            return Ok(from);
        }
    };
    let forward = at.character() == open;
    let mut depth = 0;
    while at.line.first_row.abs_diff(from.row) <= BRACKET_ROWS {
        let character = at.character();
        if character == open || character == close {
            depth += if (character == open) == forward {
                1
            } else {
                -1
            };
        }
        if depth == 0 {
            return Ok(at.place());
        }
        let next = if forward {
            at.next(text)?
        } else {
            at.previous(text)?
        };
        let Some(next) = next else {
            break;
        };
        at = next;
    }
    Ok(from)
}

pub(super) fn prompt(text: &Text, from: Place, toward: Toward, count: u32) -> Result<Place> {
    repeat(from, count, |at| {
        let row = next_prompt(text.terminal, at.row, toward)?;
        Ok(row.map_or(at, |row| Place::new(row, 0)))
    })
}
