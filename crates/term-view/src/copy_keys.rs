//! The keys of copy mode. They are the ones of the Mac app, with Ctrl for Cmd.

use dinorex_term::{CharacterSearch, Motion, Selecting, Toward};
use gpui::Keystroke;

use Motion::*;

/// What a key can do in copy mode. See [`TerminalView::copy_mode_action`].
///
/// [`TerminalView::copy_mode_action`]: crate::TerminalView::copy_mode_action
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyModeAction {
    Move(Motion),
    /// The same, and selects on the way.
    SelectTo(Motion),
    /// Starts to select this way, or stops.
    Select(Selecting),
    SwapEnds,
    /// Copies the selection and leaves.
    Yank,
    CopyToLineEnd,
    /// Opens the find bar. Enter then goes this way from the cursor.
    Search(Toward),
    SearchAgain,
    SearchOpposite,
    /// The next key is the character to go to.
    FindCharacter {
        forward: bool,
        till: bool,
    },
    FindCharacterAgain,
    FindCharacterOpposite,
    /// A part of the count of the next motion. 0 without a count goes to the start of the line.
    Digit(u8),
    Leave,
}

use CopyModeAction::*;

/// The key that is typed, or its name with what is held. One line for each: a key mode can replace
/// the table.
pub const COPY_MODE_KEYS: &[(&str, CopyModeAction)] = &[
    ("h", Move(Left)),
    ("left", Move(Left)),
    ("l", Move(Right)),
    ("right", Move(Right)),
    ("k", Move(Up)),
    ("up", Move(Up)),
    ("j", Move(Down)),
    ("down", Move(Down)),
    ("w", Move(WordForward)),
    ("b", Move(WordBackward)),
    ("e", Move(WordEnd)),
    ("W", Move(BigWordForward)),
    ("B", Move(BigWordBackward)),
    ("E", Move(BigWordEnd)),
    ("home", Move(LineStart)),
    ("^", Move(LineFirstNonBlank)),
    ("$", Move(LineEnd)),
    ("end", Move(LineEnd)),
    ("H", Move(ScreenTop)),
    ("M", Move(ScreenMiddle)),
    ("L", Move(ScreenBottom)),
    ("ctrl-u", Move(HalfPageUp)),
    ("ctrl-d", Move(HalfPageDown)),
    ("ctrl-b", Move(PageUp)),
    ("pageup", Move(PageUp)),
    ("ctrl-f", Move(PageDown)),
    ("pagedown", Move(PageDown)),
    ("ctrl-y", Move(ScrollUp)),
    ("ctrl-e", Move(ScrollDown)),
    ("g", Move(HistoryTop)),
    ("G", Move(HistoryBottom)),
    ("{", Move(ParagraphBackward)),
    ("}", Move(ParagraphForward)),
    ("%", Move(MatchingBracket)),
    ("shift-left", SelectTo(Left)),
    ("shift-right", SelectTo(Right)),
    ("shift-up", SelectTo(Up)),
    ("shift-down", SelectTo(Down)),
    ("alt-shift-left", SelectTo(WordBackward)),
    ("alt-shift-right", SelectTo(WordForward)),
    ("ctrl-shift-left", SelectTo(LineStart)),
    ("ctrl-shift-right", SelectTo(LineEnd)),
    ("ctrl-shift-up", SelectTo(HistoryTop)),
    ("ctrl-shift-down", SelectTo(HistoryBottom)),
    ("shift-home", SelectTo(LineStart)),
    ("shift-end", SelectTo(LineEnd)),
    ("shift-pageup", SelectTo(PageUp)),
    ("shift-pagedown", SelectTo(PageDown)),
    ("v", Select(Selecting::Characters)),
    ("V", Select(Selecting::Lines)),
    ("ctrl-v", Select(Selecting::Block)),
    ("o", SwapEnds),
    ("y", Yank),
    ("enter", Yank),
    ("D", CopyToLineEnd),
    ("/", Search(Toward::Newer)),
    ("?", Search(Toward::Older)),
    ("n", SearchAgain),
    ("N", SearchOpposite),
    ("f", FIND),
    ("F", FIND_BACK),
    ("t", TILL),
    ("T", TILL_BACK),
    (";", FindCharacterAgain),
    (",", FindCharacterOpposite),
    ("0", Digit(0)),
    ("1", Digit(1)),
    ("2", Digit(2)),
    ("3", Digit(3)),
    ("4", Digit(4)),
    ("5", Digit(5)),
    ("6", Digit(6)),
    ("7", Digit(7)),
    ("8", Digit(8)),
    ("9", Digit(9)),
    ("escape", Leave),
    ("q", Leave),
];

const FIND: CopyModeAction = find(true, false);
const FIND_BACK: CopyModeAction = find(false, false);
const TILL: CopyModeAction = find(true, true);
const TILL_BACK: CopyModeAction = find(false, true);

const fn find(forward: bool, till: bool) -> CopyModeAction {
    FindCharacter { forward, till }
}

/// What a key gives, as in the table. What is typed comes first, so that the signs are where the
/// layout of the user has them.
pub fn name(keystroke: &Keystroke) -> String {
    let modifiers = keystroke.modifiers;
    if let Some(character) = typed(keystroke) {
        return character.to_string();
    }
    let mut name = String::new();
    for (is_held, prefix) in [
        (modifiers.control, "ctrl-"),
        (modifiers.alt, "alt-"),
        (modifiers.shift, "shift-"),
        (modifiers.platform, "super-"),
    ] {
        if is_held {
            name += prefix;
        }
    }
    name + &keystroke.key
}

/// The character that a key types. AltGr is not a modifier here: it is a part of the layout.
pub fn typed(keystroke: &Keystroke) -> Option<char> {
    let modifiers = keystroke.modifiers;
    if modifiers.control || modifiers.alt || modifiers.platform {
        return None;
    }
    let mut characters = keystroke.key_char.as_ref()?.chars();
    let character = characters.next().filter(|typed| !typed.is_control());
    character.filter(|_| characters.next().is_none())
}

pub fn action(name: &str) -> Option<CopyModeAction> {
    let line = COPY_MODE_KEYS.iter().find(|(key, _)| *key == name);
    line.map(|(_, action)| *action)
}

/// What was typed before the key that will use it.
#[derive(Default)]
pub struct Pending {
    pub count: Option<u32>,
    /// The next character is the one to go to.
    pub search: Option<CharacterSearch>,
}

impl Pending {
    /// More than any scrollback has.
    const LARGEST: u32 = 99_999_999;

    pub fn add_digit(&mut self, digit: u8) {
        let count = self.count.unwrap_or(0).saturating_mul(10);
        self.count = Some((count + u32::from(digit)).min(Self::LARGEST));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn key(text: &'static str, typed: Option<&str>) -> Keystroke {
        let mut keystroke = Keystroke::parse(text).unwrap();
        keystroke.key_char = typed.map(str::to_owned);
        keystroke
    }

    #[test]
    fn a_key_is_what_it_types_on_any_layout() {
        assert_eq!(name(&key("shift-4", Some("$"))), "$");
        // French: the dollar has its own key, and digits need shift.
        assert_eq!(name(&key("$", Some("$"))), "$");
        assert_eq!(name(&key("shift-&", Some("1"))), "1");
        assert_eq!(name(&key("shift-g", Some("G"))), "G");
        assert_eq!(name(&key("ctrl-shift-left", None)), "ctrl-shift-left");
        assert_eq!(name(&key("ctrl-v", None)), "ctrl-v");
        assert_eq!(name(&key("enter", Some("\n"))), "enter");
    }

    #[test]
    fn every_key_has_one_line() {
        let mut keys = HashSet::new();
        for (key, _) in COPY_MODE_KEYS {
            assert!(keys.insert(key), "{key} is there twice");
        }
    }

    #[test]
    fn a_count_does_not_overflow() {
        let mut pending = Pending::default();
        for _ in 0..30 {
            pending.add_digit(9);
        }
        assert_eq!(pending.count, Some(Pending::LARGEST));
    }
}
