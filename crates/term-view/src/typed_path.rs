//! For Insert Path: the path that the user has started to type, and the one to write in its place.

use std::path::Path;

use dinorex_term::Frame;
use gpui::{Bounds, Context, Pixels, Window};
use rex_client::{Input, Key, KeyAction};

use crate::paste::quote;
use crate::view::TerminalView;

impl TerminalView {
    /// Where the cursor was in the last drawing, in the window.
    pub fn cursor_bounds(&self) -> Option<Bounds<Pixels>> {
        let (grid, cursor) = (self.grid.as_ref()?, self.frame.cursor?);
        let columns = cursor.column..cursor.column + 1;
        Some(grid.cells(&columns, cursor.row.into()))
    }

    /// The path that ends at the cursor. Empty when there is none, and in copy mode: its cursor is
    /// not the one of the program.
    pub fn started_path(&self) -> String {
        match self.is_copying() || self.frame.copying.is_some() {
            true => String::new(),
            false => started_path(&self.frame),
        }
    }

    /// Writes a path in place of the one that was started, so that a shell reads it as one word.
    pub fn insert_path(
        &mut self,
        started: &str,
        path: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_copy_mode(window, cx);
        self.before_typing(cx);
        // Only what is still there is erased: the program can have written since.
        let started = match self.started_path() == started {
            true => started,
            false => "",
        };
        let word = shell_word(path);
        let rest = word.strip_prefix(started);
        if rest.is_none() {
            for _ in started.chars() {
                for action in [KeyAction::Press, KeyAction::Release] {
                    let key = Key::press("backspace");
                    self.send(Input::Key(Key { action, ..key }));
                }
            }
        }
        let text = rest.unwrap_or(&word).to_owned();
        if !text.is_empty() {
            self.paste_checked(text, cx);
        }
    }
}

fn started_path(frame: &Frame) -> String {
    let line = |cursor: dinorex_term::Cursor| {
        let row = &frame.lines.get(usize::from(cursor.row))?.row;
        let mut cells = row.cells.iter();
        let at_cursor = cells.find(|cell| cell.column >= cursor.column);
        // Empty cells at the end of a row have no text.
        let last = row
            .cells
            .last()
            .map_or(0, |cell| cell.column + cell.width());
        let end = match at_cursor {
            Some(cell) => cell.byte as usize,
            None if last == cursor.column => row.text.len(),
            None => return None,
        };
        Some(row.text[..end].to_owned())
    };
    let line = frame.cursor.and_then(line).unwrap_or_default();
    let word = line.rsplit(char::is_whitespace).next().unwrap_or_default();
    let is_plain = !word.contains(['\'', '"', '\\', '$', '`', '*']);
    let is_path = word.contains('/') || word == "~" || word == "..";
    let is_path = is_path && !word.contains("://");
    match is_plain && is_path {
        true => word.to_owned(),
        false => String::new(),
    }
}

/// A path as one word for a shell. `~` stays outside of the quotes, where it means the home folder.
pub fn shell_word(path: &str) -> String {
    match path.strip_prefix("~/") {
        Some("") => "~/".to_owned(),
        Some(rest) => format!("~/{}", quote(Path::new(rest))),
        None if path == "~" => path.to_owned(),
        // A program would read it as an option.
        None if path.starts_with('-') => quote(Path::new(&format!("./{path}"))),
        None => quote(Path::new(path)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_one_word() {
        assert_eq!(shell_word("~/my files/a.txt"), "~/'my files/a.txt'");
        assert_eq!(shell_word("~/dev/"), "~/dev/");
        assert_eq!(shell_word("/tmp/it's"), r"'/tmp/it'\''s'");
        assert_eq!(shell_word("-rf"), "./-rf");
        assert_eq!(shell_word("a$(b)"), "'a$(b)'");
    }
}
