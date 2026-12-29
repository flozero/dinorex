//! Finds items by their title, subtitle and keywords.

use super::{Item, Section};
use gpui::SharedString;
use nucleo_matcher::pattern::{Atom, AtomKind, CaseMatching, Normalization};
use nucleo_matcher::{Config, Matcher, Utf32String, chars};
use std::cmp::Reverse;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// An item of a page: its section, and its place in that section.
pub type Place = (usize, usize);

/// The least is the best. For "new", "New Tab" comes before "Move to New Window".
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    score: Reverse<u32>,
    disabled: bool,
    /// The title does not begin with a typed word.
    is_inside: bool,
    title_words: usize,
}

/// How much a match counts: the whole word in the title, only its letters in the title, or the
/// whole word in the subtitle or the keywords.
const TITLE_WEIGHT: u32 = 15;
const LETTERS_WEIGHT: u32 = 10;
const OTHER_WEIGHT: u32 = 6;

/// The letters that were found, as ranges of bytes.
#[derive(Debug, Default, PartialEq)]
pub struct Marks {
    pub title: Vec<Range<usize>>,
    pub subtitle: Vec<Range<usize>>,
}

pub struct Search {
    matcher: Matcher,
    sections: Vec<Vec<Entry>>,
    words: Vec<Word>,
}

/// The texts of an item, ready for the matcher.
struct Entry {
    title: Utf32String,
    title_words: usize,
    subtitle: Utf32String,
    keywords: Utf32String,
    disabled: bool,
}

/// A typed word. Letters of a title may be skipped, but other texts need the whole word:
/// a long path has almost any letters in order.
struct Word {
    whole: Atom,
    letters: Atom,
    start: Atom,
}

/// Where a word is.
#[derive(Clone, Copy, PartialEq)]
enum Match {
    Title,
    TitleLetters,
    Subtitle,
    Keywords,
}

impl Entry {
    fn new(item: &Item) -> Self {
        let text = |text: &SharedString| letters(text);
        Self {
            title: text(&item.title),
            title_words: item.title.split_whitespace().count(),
            subtitle: item.subtitle.as_ref().map(text).unwrap_or_default(),
            keywords: text(&item.keywords),
            disabled: item.disabled.is_some(),
        }
    }
}

impl Word {
    fn new(word: &str) -> Self {
        let atom = |kind| {
            Atom::new(
                word,
                CaseMatching::Ignore,
                Normalization::Smart,
                kind,
                false,
            )
        };
        Self {
            whole: atom(AtomKind::Substring),
            letters: atom(AtomKind::Fuzzy),
            start: atom(AtomKind::Prefix),
        }
    }

    /// The text where the word fits best, and how well.
    fn best(&self, entry: &Entry, matcher: &mut Matcher) -> Option<(u32, Match)> {
        let mut score = |atom: &Atom, text: &Utf32String, weight, place| {
            let score = atom.score(text.slice(..), matcher)?;
            Some((u32::from(score) * weight, place))
        };
        let title = score(&self.whole, &entry.title, TITLE_WEIGHT, Match::Title).or_else(|| {
            let weight = LETTERS_WEIGHT;
            score(&self.letters, &entry.title, weight, Match::TitleLetters)
        });
        let subtitle = score(&self.whole, &entry.subtitle, OTHER_WEIGHT, Match::Subtitle);
        let keywords = score(&self.whole, &entry.keywords, OTHER_WEIGHT, Match::Keywords);
        // On a tie the first one stays, so that the title gets the marks.
        [title, subtitle, keywords]
            .into_iter()
            .flatten()
            .reduce(|best, other| if other.0 > best.0 { other } else { best })
    }
}

impl Search {
    pub fn new(sections: &[Section]) -> Self {
        let entries = |section: &Section| section.items.iter().map(Entry::new).collect();
        Self {
            matcher: Matcher::new(Config::DEFAULT),
            sections: sections.iter().map(entries).collect(),
            words: Vec::new(),
        }
    }

    /// The items that have every word of `typed`, best first. Items stay with their section, and
    /// the section of the best item is first. Without words, everything is in its own order.
    pub fn find(&mut self, typed: &str) -> Vec<Place> {
        self.words = without_accents(typed)
            .split_whitespace()
            .map(Word::new)
            .collect();
        let mut sections: Vec<Vec<(Rank, Place)>> = Vec::new();
        for (section, entries) in self.sections.iter().enumerate() {
            let mut found = Vec::new();
            for (index, entry) in entries.iter().enumerate() {
                if let Some(rank) = rank(&self.words, entry, &mut self.matcher) {
                    found.push((rank, (section, index)));
                }
            }
            // The sorts are stable: equal items and sections keep their order.
            found.sort_by_key(|(rank, _)| *rank);
            sections.push(found);
        }
        sections.retain(|found| !found.is_empty());
        sections.sort_by_key(|found| found[0].0);
        let places = sections.into_iter().flatten();
        places.map(|(_, place)| place).collect()
    }

    /// Which letters of an item the last search found.
    pub fn marks(&mut self, (section, index): Place, item: &Item) -> Marks {
        let entry = &self.sections[section][index];
        let (mut title, mut subtitle) = (Vec::new(), Vec::new());
        for word in &self.words {
            match word.best(entry, &mut self.matcher) {
                Some((_, Match::Title)) => {
                    let text = entry.title.slice(..);
                    word.whole.indices(text, &mut self.matcher, &mut title);
                }
                Some((_, Match::TitleLetters)) => {
                    let text = entry.title.slice(..);
                    word.letters.indices(text, &mut self.matcher, &mut title);
                }
                Some((_, Match::Subtitle)) => {
                    let text = entry.subtitle.slice(..);
                    word.whole.indices(text, &mut self.matcher, &mut subtitle);
                }
                _ => {}
            }
        }
        Marks {
            title: ranges(&item.title, title),
            subtitle: item
                .subtitle
                .as_ref()
                .map_or_else(Vec::new, |text| ranges(text, subtitle)),
        }
    }
}

/// `None` if a word is missing.
fn rank(words: &[Word], entry: &Entry, matcher: &mut Matcher) -> Option<Rank> {
    if words.is_empty() {
        return Some(Rank::default());
    }
    let scores = words.iter().map(|word| word.best(entry, matcher));
    let score = scores
        .map(|best| best.map(|(score, _)| score))
        .sum::<Option<u32>>()?;
    let begins = |word: &Word| word.start.score(entry.title.slice(..), matcher).is_some();
    Some(Rank {
        score: Reverse(score),
        disabled: entry.disabled,
        is_inside: !words.iter().any(begins),
        title_words: entry.title_words,
    })
}

/// The first character of each letter, without its accent.
fn plain_letters(text: &str) -> impl Iterator<Item = char> {
    let letters = text.graphemes(true);
    letters.filter_map(|letter| letter.chars().next().map(chars::normalize))
}

fn without_accents(text: &str) -> String {
    plain_letters(text).collect()
}

/// A text for the matcher, with one character for each letter.
fn letters(text: &str) -> Utf32String {
    if text.is_ascii() {
        return Utf32String::Ascii(text.into());
    }
    let mut plain = without_accents(text);
    if plain.is_ascii() {
        return Utf32String::Ascii(plain.into());
    }
    // The matcher (0.3.1) never finds a word at the very end of a text that is not ASCII.
    plain.push(' ');
    Utf32String::Unicode(plain.chars().collect())
}

/// The matcher counts letters, and a line of text counts bytes.
fn ranges(text: &str, mut found: Vec<u32>) -> Vec<Range<usize>> {
    if found.is_empty() {
        return Vec::new();
    }
    found.sort_unstable();
    found.dedup();
    let letters = text.grapheme_indices(true);
    let letter_ranges: Vec<_> = letters
        .map(|(start, letter)| start..start + letter.len())
        .collect();
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for index in found {
        let Some(letter) = letter_ranges.get(index as usize).cloned() else {
            continue;
        };
        match ranges.last_mut() {
            Some(last) if last.end == letter.start => last.end = letter.end,
            _ => ranges.push(letter),
        }
    }
    ranges
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
