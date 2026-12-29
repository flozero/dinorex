//! Links: the ones a program marks (OSC 8), web addresses and files in plain text.

mod file;
mod spot;
mod web;

use std::ops::Range;
use std::path::PathBuf;

pub use spot::Spot;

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
    Address(String),
    /// A file or a folder of this machine.
    File {
        path: PathBuf,
        line: Option<u32>,
        column: Option<u32>,
    },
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
            Target::File { .. } => web::shows_another(&self.text, "file://"),
        }
    }
}
