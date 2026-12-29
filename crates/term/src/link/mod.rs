//! Links: the ones a program marks (OSC 8), web addresses and files in plain text.

mod file;
mod files;
mod spot;
mod web;

use std::ops::Range;
use std::path::PathBuf;

pub use files::Files;
pub use spot::Spot;

use crate::folder;

/// What opens without a question. Any program can write a link, and other kinds start other
/// programs. The links of `rex` only show a place of the app.
const SAFE_SCHEMES: [&str; 4] = ["https", "http", "mailto", "rex"];
/// They carry a program or a page of their own, and no app takes them.
const REFUSED_SCHEMES: [&str; 5] = ["javascript", "data", "vbscript", "blob", "about"];

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub target: Target,
    /// What the screen shows.
    pub text: String,
    /// The cells it covers, to underline them.
    pub spans: Vec<Span>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// Its scheme is one of a few that are safe to open.
    Address(String),
    /// Another app opens it, such as `ssh://…`: ask the user first.
    App(String),
    /// A file or a folder of the machine that the terminal shows.
    File {
        path: PathBuf,
        line: Option<u32>,
        column: Option<u32>,
    },
}

impl Target {
    /// Where an address goes, if it may be opened. `files` is `None` when nobody knows whose files
    /// the terminal shows.
    fn of_address(address: &str, files: Option<&Files>) -> Option<Self> {
        let (scheme, _) = address.split_once(':')?;
        if scheme.eq_ignore_ascii_case("file") {
            return Some(Target::File {
                path: folder::on_machine(address, &files?.host)?,
                line: None,
                column: None,
            });
        }
        let is_in = |schemes: &[&str]| schemes.iter().any(|it| scheme.eq_ignore_ascii_case(it));
        if is_in(&SAFE_SCHEMES) {
            return Some(Target::Address(address.to_owned()));
        }
        let is_link = is_scheme(scheme) && address.len() > scheme.len() + 1;
        (is_link && !is_in(&REFUSED_SCHEMES)).then(|| Target::App(plain(address)))
    }

    /// The kind of a link to an app, such as `ssh`.
    pub fn app_scheme(&self) -> Option<String> {
        let Target::App(address) = self else {
            return None;
        };
        Some(address.split(':').next()?.to_ascii_lowercase())
    }
}

/// The same address with only letters that everybody can read: what hides, turns the text around or
/// looks like another letter is written as `%E2%80%AE`.
pub fn plain(address: &str) -> String {
    let mut plain = String::with_capacity(address.len());
    for byte in address.bytes() {
        match byte.is_ascii_graphic() {
            true => plain.push(char::from(byte)),
            false => plain.push_str(&format!("%{byte:02X}")),
        }
    }
    plain
}

fn is_scheme(text: &str) -> bool {
    let mut letters = text.chars();
    letters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && letters.all(|letter| letter.is_ascii_alphanumeric() || "+-.".contains(letter))
}

/// Neighbor cells of one row.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    /// Counted from the first line of the frame. A long link can start above it.
    pub row: i32,
    pub columns: Range<u16>,
}

impl Link {
    /// True when the text shows an address, and the link goes to another one: ask the user first.
    pub fn is_misleading(&self) -> bool {
        match &self.target {
            Target::Address(address) | Target::App(address) => {
                web::shows_another(&self.text, address)
            }
            Target::File { path, .. } => {
                let shown = folder::on_this_machine(&self.text);
                shown.as_ref() != Some(path) && web::shows_another(&self.text, "file://")
            }
        }
    }
}
