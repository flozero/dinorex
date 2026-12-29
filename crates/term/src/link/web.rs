//! Finds addresses such as `https://…` in plain text.

use std::ops::Range;

const SCHEMES: [&str; 15] = [
    "https://",
    "http://",
    "ftp://",
    "file://",
    "ssh://",
    "vscode://",
    "git://",
    "ipfs://",
    "ipns://",
    "gemini://",
    "gopher://",
    "rex://",
    "mailto:",
    "tel:",
    "magnet:",
];

/// The address that contains the character `at`.
pub(super) fn find(text: &[char], at: usize) -> Option<Range<usize>> {
    if !can_be_in_address(text[at]) {
        return None;
    }
    let mut first = at;
    while first > 0 && can_be_in_address(text[first - 1]) {
        first -= 1;
    }
    let mut last = at;
    while last + 1 < text.len() && can_be_in_address(text[last + 1]) {
        last += 1;
    }
    // The nearest start wins: two addresses can touch, as in `https://a,https://b`.
    let start = (first..=at)
        .rev()
        .find(|start| starts_address(text, *start))?;
    let mut end = start + 1;
    while end <= last && !starts_address(text, end) {
        end += 1;
    }
    let end = without_punctuation(text, start, end);
    let scheme = scheme_length(&text[start..])?;
    (at < end && end > start + scheme).then_some(start..end)
}

fn starts_address(text: &[char], at: usize) -> bool {
    // `xhttps://` is not an address.
    let after_letter = at > 0 && text[at - 1].is_ascii_alphanumeric();
    !after_letter && scheme_length(&text[at..]).is_some()
}

fn scheme_length(text: &[char]) -> Option<usize> {
    let matches = |scheme: &&str| {
        text.len() >= scheme.len()
            && scheme
                .chars()
                .zip(text)
                .all(|(expected, found)| expected.eq_ignore_ascii_case(found))
    };
    SCHEMES
        .iter()
        .find(|scheme| matches(scheme))
        .map(|scheme| scheme.len())
}

fn can_be_in_address(character: char) -> bool {
    !(character.is_whitespace()
        || character.is_control()
        || "\"<>`{}|\\^".contains(character)
        || is_wide_punctuation(character))
}

/// Chinese, Japanese and typographic marks that end a link.
pub(super) fn is_wide_punctuation(character: char) -> bool {
    "\u{ff1a}\u{ff0c}\u{3001}\u{3002}\u{ff1b}\u{ff01}\u{ff1f}\u{ff08}\u{ff09}\u{3010}\u{3011}\
     \u{300c}\u{300d}\u{300e}\u{300f}\u{300a}\u{300b}\u{201c}\u{201d}\u{2018}\u{2019}\u{2026}"
        .contains(character)
}

/// Leaves out the end of a sentence, and a bracket that was opened before the address.
fn without_punctuation(text: &[char], start: usize, mut end: usize) -> usize {
    while end > start {
        let inside = &text[start..end - 1];
        let opened = |open: char, close: char| {
            let count = |wanted| inside.iter().filter(|found| **found == wanted).count();
            count(open) > count(close)
        };
        let keep = match text[end - 1] {
            ')' => opened('(', ')'),
            ']' => opened('[', ']'),
            '.' | ',' | ':' | ';' | '!' | '?' | '\'' | '*' => false,
            _ => true,
        };
        if keep {
            break;
        }
        end -= 1;
    }
    end
}

/// Whether a text looks like an address, but not like the start of this one.
pub(super) fn shows_another(text: &str, address: &str) -> bool {
    let shown = text.trim();
    let is_cut = shown.ends_with('\u{2026}') || shown.ends_with("...");
    let shown = shown.trim_end_matches(['\u{2026}', '.', '/']);
    if !looks_like_address(shown) {
        return false;
    }
    let shown = simplify(shown);
    let address = simplify(address);
    let Some(rest) = address.strip_prefix(&shown) else {
        return true;
    };
    // `example.com` must not pass for `example.com.evil.org`.
    let whole_host = rest.is_empty() || rest.starts_with(['/', '?', '#', ':']);
    !(whole_host || is_cut && shown.contains('/'))
}

fn simplify(address: &str) -> String {
    let lower = address.to_lowercase();
    let start = lower.find("://").map_or(0, |at| at + 3);
    let bare = &lower[start..];
    bare.strip_prefix("www.").unwrap_or(bare).to_owned()
}

fn looks_like_address(text: &str) -> bool {
    if text.contains(char::is_whitespace) {
        return false;
    }
    if text.contains("://") || text.starts_with("www.") {
        return true;
    }
    let host = text.split('/').next().unwrap_or(text);
    let Some((name, ending)) = host.rsplit_once('.') else {
        return false;
    };
    // Without a path, `main.rs` is a file: only the best known endings count.
    let known = ["com", "org", "net", "io", "dev", "app"].contains(&ending);
    let has_path = text.contains('/') && ending.chars().all(|c| c.is_ascii_alphabetic());
    !name.is_empty() && ending.len() >= 2 && (known || has_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `text` has a `|` before the character under the pointer.
    fn found(text: &str) -> Option<String> {
        let at = text.chars().position(|c| c == '|').unwrap();
        let text: Vec<char> = text.replacen('|', "", 1).chars().collect();
        find(&text, at).map(|range| text[range].iter().collect())
    }

    #[test]
    fn finds_the_whole_address() {
        for (text, expected) in [
            (
                "see https://exa|mple.com/a?b=c#d now",
                "https://example.com/a?b=c#d",
            ),
            ("(|https://example.com)", "https://example.com"),
            (
                "https://en.example.org/Rust_(ga|me).",
                "https://en.example.org/Rust_(game)",
            ),
            ("[x](https://a.b/|c), and", "https://a.b/c"),
            ("https://a.b,https://c.|d", "https://c.d"),
            ("https://a|.b,https://c.d", "https://a.b"),
            (
                "\u{8bf7}\u{770b}\u{ff1a}http|s://a.b\u{3002}",
                "https://a.b",
            ),
            ("mailto:me@exam|ple.com", "mailto:me@example.com"),
            ("\"http://localhost:51|73/\"", "http://localhost:5173/"),
        ] {
            assert_eq!(found(text).as_deref(), Some(expected), "{text}");
        }
    }

    #[test]
    fn leaves_the_rest_alone() {
        for text in [
            "se|e https://a.b",
            "https://a.b| x",
            "https:/|/",
            "a|:b",
            "https://a.b|.",
        ] {
            assert_eq!(found(text), None, "{text}");
        }
    }

    #[test]
    fn knows_when_a_text_shows_another_address() {
        for (text, address) in [
            ("https://example.com", "https://evil.org"),
            ("example.com", "https://example.com.evil.org"),
            (
                "https://example.com\u{2026}",
                "https://example.com.evil.org",
            ),
            ("docs.example.rs/a", "https://docs.example.rs/b"),
            ("www.example.com", "file://"),
        ] {
            assert!(shows_another(text, address), "{text} {address}");
        }
        for (text, address) in [
            ("click here", "https://evil.org"),
            ("main.rs", "https://example.com/main.rs"),
            ("Example.com/", "https://www.example.com"),
            ("https://example.com", "https://example.com/?from=mail"),
            (
                "https://example.com/a/lo\u{2026}",
                "https://example.com/a/long",
            ),
        ] {
            assert!(!shows_another(text, address), "{text} {address}");
        }
    }
}
