//! What the keys do in a picker.

use super::list::Move;
use gpui::{Keystroke, Modifiers, SharedString};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Move(Move),
    Choose,
    Back,
    /// Deletes a letter, or goes back when there is none.
    Delete,
    /// Moves, or completes the text.
    Tab,
}

/// `vim` lets Ctrl+J and Ctrl+K move.
pub fn command(keys: &Keystroke, vim: bool) -> Option<Command> {
    let Modifiers {
        control,
        alt,
        shift,
        platform,
        function: _,
    } = keys.modifiers;
    if platform {
        return None;
    }
    let to = |to| Some(Command::Move(to));
    match (keys.key.as_str(), control, alt, shift) {
        ("down", false, false, false) => to(Move::Down),
        ("up", false, false, false) => to(Move::Up),
        ("n", true, false, false) => to(Move::Down),
        ("p", true, false, false) => to(Move::Up),
        ("j", true, false, false) if vim => to(Move::Down),
        ("k", true, false, false) if vim => to(Move::Up),
        ("pagedown", false, false, false) | ("down", false, true, false) => to(Move::PageDown),
        ("pageup", false, false, false) | ("up", false, true, false) => to(Move::PageUp),
        ("home", false, false, false) | ("up", true, false, false) => to(Move::First),
        ("end", false, false, false) | ("down", true, false, false) => to(Move::Last),
        ("tab", false, false, true) => to(Move::Up),
        ("tab", false, false, false) => Some(Command::Tab),
        ("enter", false, false, false) => Some(Command::Choose),
        ("escape", false, false, _) => Some(Command::Back),
        ("backspace", false, false, _) => Some(Command::Delete),
        _ => None,
    }
}

/// The number of Ctrl+1 to 9. A layout may need Shift for its digits, so the place of the key
/// counts when it types something else.
pub fn number(keys: &Keystroke) -> Option<usize> {
    let raw = gpui::raw_key();
    let without_shift = raw.and_then(|raw| raw.unshifted);
    number_of(keys, without_shift, raw.map(|raw| raw.code))
}

fn number_of(
    keys: &Keystroke,
    without_shift: Option<char>,
    evdev_code: Option<u32>,
) -> Option<usize> {
    if keys.modifiers != Modifiers::control() {
        return None;
    }
    let digit = |key: char| key.to_digit(10).filter(|digit| *digit > 0);
    // The keys 1 to 9 have the codes 2 to 10.
    let from_place = |code: u32| code.checked_sub(1).filter(|place| (1..=9).contains(place));
    let digit = (keys.key.parse().ok().and_then(digit))
        .or_else(|| without_shift.and_then(digit))
        .or_else(|| evdev_code.and_then(from_place))?;
    Some(digit as usize)
}

/// Whether the pressed keys are `wanted`, which is written as `ctrl-enter`.
pub fn are(pressed: &Keystroke, wanted: &'static str) -> bool {
    parse(wanted)
        .is_some_and(|wanted| wanted.key == pressed.key && wanted.modifiers == pressed.modifiers)
}

/// Whether a click with these modifiers does the same as `wanted`.
pub fn are_click(modifiers: Modifiers, wanted: &'static str) -> bool {
    parse(wanted).is_some_and(|wanted| wanted.key == "enter" && wanted.modifiers == modifiers)
}

fn parse(keys: &'static str) -> Option<Keystroke> {
    let parsed = Keystroke::parse(keys);
    debug_assert!(parsed.is_ok(), "unknown keys: {keys}");
    parsed.ok()
}

/// `ctrl-enter` is shown as `Ctrl+Enter`.
pub fn readable(keys: &str) -> SharedString {
    let capital = |key: &str| key[..1].to_uppercase() + &key[1..];
    let keys: Vec<_> = keys.split('-').map(capital).collect();
    keys.join("+").into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(keys: &'static str) -> Keystroke {
        Keystroke::parse(keys).expect("known keys")
    }

    #[test]
    fn ctrl_j_and_k_are_an_option() {
        let down = Some(Command::Move(Move::Down));
        assert_eq!(command(&keys("ctrl-j"), true), down);
        assert_eq!(command(&keys("ctrl-j"), false), None);
        assert_eq!(command(&keys("ctrl-n"), false), down);
    }

    #[test]
    fn keys_of_the_field_stay_with_it() {
        for other in [
            "left",
            "shift-home",
            "ctrl-a",
            "shift-down",
            "j",
            "ctrl-backspace",
        ] {
            assert_eq!(command(&keys(other), true), None, "{other}");
        }
    }

    #[test]
    fn numbers_come_from_every_layout() {
        let number = |pressed: &'static str, code| number_of(&keys(pressed), None, code);
        assert_eq!(number("ctrl-3", None), Some(3));
        // On a French keyboard, the third key types a quote.
        assert_eq!(number("ctrl-\"", Some(4)), Some(3));
        assert_eq!(number("ctrl-a", Some(30)), None);
        assert_eq!(number("ctrl-0", Some(11)), None);
        assert_eq!(number("3", None), None);
        assert_eq!(number("ctrl-shift-3", None), None);
    }

    #[test]
    fn keys_are_readable() {
        assert_eq!(readable("ctrl-shift-enter"), "Ctrl+Shift+Enter");
        assert!(are(&keys("ctrl-enter"), "ctrl-enter"));
        assert!(!are(&keys("enter"), "ctrl-enter"));
        assert!(are_click(Modifiers::alt(), "alt-enter"));
        assert!(!are_click(Modifiers::none(), "ctrl-enter"));
    }
}
