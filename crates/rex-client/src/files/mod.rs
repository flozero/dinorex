//! Files of the server: list, read, write, and copies in both directions.
//!
//! A copy is one tar archive for each file or folder. The server unpacks it out of sight, and
//! nothing appears under its name before all of it is there. A copy cannot go on after its
//! connection is lost: it fails, leaves nothing behind, and can be asked again.

mod archive;
mod drop;
mod list;
mod pack;
mod place;
mod receive;
mod send;
mod unpack;

pub use drop::{Cell, DragItem, Dropped};
pub use list::{Entry, Folder, FolderStatus};
pub use receive::Downloaded;
pub use send::Uploaded;

const FS_FLAVOR: &str = "com.superlogical.fs.fs";
const BROWSER_FLAVOR: &str = "com.superlogical.fs.browser";
/// How many parts wait between the disk and the connection.
const QUEUE: usize = 8;

/// The text of a path, as the server reads it in a request where `*`, `?` and `[` are patterns.
/// It reads a path without any of these as it is, even its `\\`.
fn literal(path: &str) -> String {
    if !path.contains(['*', '?', '[']) {
        return path.to_owned();
    }
    let mut text = String::with_capacity(path.len());
    for letter in path.chars() {
        if matches!(letter, '*' | '?' | '[' | '\\') {
            text.push('\\');
        }
        text.push(letter);
    }
    text
}

/// The name of a stream that the client chooses: a random UUID.
fn new_ref(kind: &str) -> crate::Result<String> {
    let id = std::fs::read_to_string("/proc/sys/kernel/random/uuid")
        .map_err(|error| crate::Error::Unable(format!("no random number: {error}")))?;
    Ok(format!("{kind}:{}", id.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_not_a_pattern() {
        assert_eq!(literal("/a/b c.txt"), "/a/b c.txt");
        assert_eq!(literal(r"[1]*?\x{a}"), r"\[1]\*\?\\x{a}");
        assert_eq!(literal(r"a]\b"), r"a]\b");
    }

    #[test]
    fn refs_are_different() {
        let first = new_ref("upload").unwrap();
        assert_eq!(first.len(), "upload:".len() + 36);
        assert_ne!(first, new_ref("upload").unwrap());
    }
}
