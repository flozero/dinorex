//! Programs that ask to read the clipboard, with OSC 52. Neither the server nor ghostty-vt answers
//! them.

use memchr::memmem;
use tokio::sync::watch;

const START: &[u8] = b"\x1b]52;";
/// The letters of the clipboards that a program can name are fewer than this.
const LONGEST_KINDS: usize = 16;

/// A program asks for the text of a clipboard.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipboardQuery {
    /// Which ones, in the letters of the program. The answer repeats them.
    kinds: String,
}

impl ClipboardQuery {
    /// Whether it is the text selected last, and not the one that was copied.
    pub fn is_primary(&self) -> bool {
        self.kinds.starts_with(['p', 's'])
    }

    /// What to write to the program. `encoded` is the text in base64.
    pub fn answer(&self, encoded: &str) -> String {
        format!("\x1b]52;{};{encoded}\x1b\\", self.kinds)
    }
}

/// See [`Terminal::clipboard_queries`](crate::Terminal::clipboard_queries).
pub struct ClipboardQueries(pub(crate) watch::Receiver<Option<ClipboardQuery>>);

impl ClipboardQueries {
    /// The next question. Of several that come at once, only the last one is left. `None` when the
    /// terminal is gone.
    pub async fn next(&mut self) -> Option<ClipboardQuery> {
        self.0.changed().await.ok()?;
        self.0.borrow_and_update().clone()
    }
}

/// Finds the questions in the output, wherever it is cut.
#[derive(Default)]
pub(crate) struct Finder {
    /// The start of what can be a question, until the rest comes.
    held: Vec<u8>,
}

impl Finder {
    /// The last question of these bytes.
    pub fn find(&mut self, bytes: &[u8]) -> Option<ClipboardQuery> {
        if self.held.is_empty() {
            return self.search(bytes);
        }
        let mut joined = std::mem::take(&mut self.held);
        joined.extend_from_slice(bytes);
        self.search(&joined)
    }

    fn search(&mut self, mut bytes: &[u8]) -> Option<ClipboardQuery> {
        let mut found = None;
        while let Some(start) = memmem::find(bytes, START) {
            let rest = &bytes[start + START.len()..];
            match read(rest) {
                Read::Query(query) => found = Some(query),
                Read::Other => {}
                Read::Unfinished => {
                    self.held = bytes[start..].to_vec();
                    return found;
                }
            }
            bytes = rest;
        }
        let cut = (1..START.len()).find(|length| bytes.ends_with(&START[..*length]));
        self.held = START[..cut.unwrap_or(0)].to_vec();
        found
    }
}

enum Read {
    Query(ClipboardQuery),
    /// A program that writes to the clipboard, or no OSC 52 at all.
    Other,
    Unfinished,
}

/// Reads `c;?` and the end of the sequence.
fn read(bytes: &[u8]) -> Read {
    let letters = bytes.iter().take_while(|byte| byte.is_ascii_alphanumeric());
    let length = letters.count();
    if length > LONGEST_KINDS {
        return Read::Other;
    }
    let (kinds, rest) = bytes.split_at(length);
    const ENDS: [&[u8]; 2] = [b";?\x07", b";?\x1b\\"];
    if ENDS.iter().any(|end| rest.starts_with(end)) {
        let kinds = String::from_utf8_lossy(kinds).into_owned();
        Read::Query(ClipboardQuery { kinds })
    } else if ENDS.iter().any(|end| end.starts_with(rest)) {
        Read::Unfinished
    } else {
        Read::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(parts: &[&[u8]]) -> Vec<String> {
        let mut finder = Finder::default();
        let queries = parts.iter().filter_map(|part| finder.find(part));
        queries.map(|query| query.kinds).collect()
    }

    #[test]
    fn finds_a_question_wherever_it_is_cut() {
        for output in [&b"ab\x1b]52;c;?\x07cd"[..], b"ab\x1b]52;c;?\x1b\\cd"] {
            for cut in 0..=output.len() {
                assert_eq!(kinds(&[&output[..cut], &output[cut..]]), ["c"], "at {cut}");
            }
            let bytes: Vec<&[u8]> = output.chunks(1).collect();
            assert_eq!(kinds(&bytes), ["c"]);
        }
    }

    #[test]
    fn a_copy_or_another_sequence_is_not_a_question() {
        assert!(kinds(&[b"\x1b]52;c;aGVsbG8=\x07"]).is_empty());
        assert!(kinds(&[b"\x1b]52;c;?x\x07"]).is_empty());
        assert!(kinds(&[b"\x1b]152;c;?\x07]52;c;?\x07"]).is_empty());
        assert!(kinds(&[b"\x1b]52;", &[b'c'; 40], b";?\x07"]).is_empty());
    }

    #[test]
    fn the_last_of_several_questions_wins() {
        assert_eq!(kinds(&[b"\x1b]52;c;?\x07\x1b]52;p;?\x07"]), ["p"]);
        assert_eq!(kinds(&[b"\x1b]52;c;x\x1b]52;;?\x07"]), [""]);
    }

    #[test]
    fn the_answer_repeats_the_letters() {
        let query = ClipboardQuery { kinds: "p".into() };
        assert!(query.is_primary());
        assert_eq!(query.answer("aGk="), "\x1b]52;p;aGk=\x1b\\");
    }
}
