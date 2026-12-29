//! Finds the names of files in plain text. A name is a link only if the file is there, so names
//! with spaces work and ordinary words are left alone.

use std::ops::Range;
use std::path::{Path, PathBuf};

use super::web::is_wide_punctuation;
use super::{Files, Target};

/// How many places a name can start or end at, on each side of the pointer. The disk is asked for
/// each pair.
const MAX_PLACES: usize = 12;
/// The longest path of Linux.
const MAX_LENGTH: usize = 4096;

pub(super) struct Found {
    pub range: Range<usize>,
    pub target: Target,
}

/// The longest name of a file that contains the character `at`, with its line number.
pub(super) fn find(text: &[char], at: usize, files: &Files) -> Option<Found> {
    if text[at].is_whitespace() {
        return None;
    }
    let is_start = |place: &usize| *place == 0 || separates(text[place - 1]);
    let starts = (0..=at).rev().filter(is_start).take(MAX_PLACES);
    let ends = ends(text, at);
    let mut best: Option<Found> = None;
    for start in starts {
        for end in &ends {
            let known = best.as_ref().map_or(0, |found| found.range.len());
            if *end <= start || end - start > MAX_LENGTH {
                continue;
            }
            let (line, column, after) = position_after(text, *end);
            if after <= at || after - start <= known {
                continue;
            }
            if let Some(path) = existing(&text[start..*end], files) {
                best = Some(Found {
                    range: start..after,
                    target: Target::File { path, line, column },
                });
            }
        }
    }
    best
}

/// Where a name can end: at the pointer or after it, or just before the line number it is on.
fn ends(text: &[char], at: usize) -> Vec<usize> {
    let is_end =
        |place: &usize| *place == text.len() || separates(text[*place]) || closes(text, *place);
    let mut ends: Vec<usize> = (at + 1..=text.len())
        .filter(is_end)
        .take(MAX_PLACES)
        .collect();
    let line_number = (1..=at).rev().take(16).filter(is_end);
    ends.extend(line_number);
    ends
}

/// A sentence can end with a name: `see main.rs.`
fn closes(text: &[char], place: usize) -> bool {
    let next = text.get(place + 1);
    text[place] == '.' && next.is_none_or(|next| next.is_whitespace())
}

fn separates(character: char) -> bool {
    character.is_whitespace()
        || "\"'`<>|()[]{},;:=".contains(character)
        || is_wide_punctuation(character)
}

/// The file with this name, if there is one.
fn existing(name: &[char], files: &Files) -> Option<PathBuf> {
    let name: String = name.iter().collect();
    if name.trim() != name || !looks_like_name(&name) {
        return None;
    }
    let path = match name.strip_prefix("~/") {
        Some(rest) => files.home.as_ref()?.join(rest),
        None => files.folder.join(&name),
    };
    (files.exists)(&path).then_some(path)
}

/// A word alone is not a link, even if a folder has that name.
fn looks_like_name(name: &str) -> bool {
    if name.contains('/') {
        return name.contains(|c| c != '/');
    }
    let extension = Path::new(name).extension();
    let is_hidden = name.starts_with('.') && name.contains(char::is_alphanumeric);
    is_hidden || extension.is_some_and(|extension| !extension.is_empty())
}

/// Reads `:12`, `:12:5`, `(12)` or `(12,5)`. Returns the line, the column, and where it ends.
fn position_after(text: &[char], end: usize) -> (Option<u32>, Option<u32>, usize) {
    let none = (None, None, end);
    let (separator, close) = match text.get(end) {
        Some(':') => (':', None),
        Some('(') => (',', Some(')')),
        _ => return none,
    };
    let Some((line, mut after)) = number(text, end + 1) else {
        return none;
    };
    let mut column = None;
    if text.get(after) == Some(&separator)
        && let Some((found, end)) = number(text, after + 1)
    {
        column = Some(found);
        after = end;
    }
    if let Some(close) = close {
        if text.get(after) != Some(&close) {
            return none;
        }
        after += 1;
    }
    (Some(line), column, after)
}

fn number(text: &[char], start: usize) -> Option<(u32, usize)> {
    let mut end = start;
    while text.get(end).is_some_and(char::is_ascii_digit) {
        end += 1;
    }
    let digits: String = text[start..end].iter().collect();
    Some((digits.parse().ok()?, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            let name = format!("dinorex-links-{}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            std::fs::create_dir_all(folder.join("src/sub")).unwrap();
            for file in [
                "src/main.rs",
                "notes.md",
                "my long name.txt",
                ".env",
                "Makefile",
            ] {
                std::fs::write(folder.join(file), "").unwrap();
            }
            Folder(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn finds_files_that_exist() {
        let folder = Folder::new();
        let found = |text: &str| {
            let at = text.chars().position(|c| c == '^').unwrap();
            let text: Vec<char> = text.replacen('^', "", 1).chars().collect();
            let found = find(&text, at, &Files::here(&folder.0))?;
            let Target::File { path, line, column } = found.target else {
                unreachable!()
            };
            let shown: String = text[found.range].iter().collect();
            assert!(path.starts_with(&folder.0));
            Some((shown, line, column))
        };
        for (text, shown, line, column) in [
            ("see src/ma^in.rs.", "src/main.rs", None, None),
            (
                "error: src/ma^in.rs:12:5: bad",
                "src/main.rs:12:5",
                Some(12),
                Some(5),
            ),
            (
                "error: src/main.rs:1^2:5: bad",
                "src/main.rs:12:5",
                Some(12),
                Some(5),
            ),
            (
                "src/^main.rs(3,4): no",
                "src/main.rs(3,4)",
                Some(3),
                Some(4),
            ),
            ("ls: notes^.md  other.md", "notes.md", None, None),
            ("rm my lo^ng name.txt now", "my long name.txt", None, None),
            ("'my long nam^e.txt'", "my long name.txt", None, None),
            ("cd src/^..", "src/..", None, None),
            (
                "\u{6587}\u{4ef6}\u{ff1a}no^tes.md\u{3002}",
                "notes.md",
                None,
                None,
            ),
            ("cat .e^nv", ".env", None, None),
        ] {
            assert_eq!(
                found(text),
                Some((shown.to_owned(), line, column)),
                "{text}"
            );
        }
        for text in [
            "the s^rc folder",
            "Make^file",
            "gone^.md",
            "a ^/ b",
            "x ^ notes.md",
        ] {
            assert_eq!(found(text), None, "{text}");
        }
    }
}
