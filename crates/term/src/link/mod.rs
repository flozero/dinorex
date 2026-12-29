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

/// What may be opened. Any program can write a link, and other kinds start other programs. The
/// links of `rex` only show a place of the app.
const SAFE_SCHEMES: [&str; 4] = ["https", "http", "mailto", "rex"];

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
        let mut safe = SAFE_SCHEMES.iter();
        safe.any(|safe| scheme.eq_ignore_ascii_case(safe))
            .then(|| Target::Address(address.to_owned()))
    }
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
            Target::Address(address) => web::shows_another(&self.text, address),
            Target::File { path, .. } => {
                let shown = folder::on_this_machine(&self.text);
                shown.as_ref() != Some(path) && web::shows_another(&self.text, "file://")
            }
        }
    }
}
