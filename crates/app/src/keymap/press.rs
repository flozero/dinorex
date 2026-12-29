//! A key that the user presses, and what it can be called in a shortcut.
//!
//! One press has several names, tried in this order:
//! 1. its character without Shift: `ctrl+shift+]`;
//! 2. the character it types: on a German keyboard `/` is Shift and 7, and still works for `alt+/`;
//! 3. what the same place types on a US keyboard, when the layout has no such letter: Russian,
//!    Greek, or the digits of a French keyboard.
//!
//! Each one also has the name of its place: `[KeyD]`.

use super::key::{Key, Mods, Name, named, us_character};
use dinorex_term_view::place_name;
use gpui::{KeyDownEvent, Keystroke, Modifiers, RawKey, Window};

#[derive(Clone, Debug, PartialEq)]
pub struct Press {
    /// Never empty. The first one is the most exact.
    pub names: Vec<Key>,
    /// A key held down is pressed again and again.
    pub held: bool,
}

/// What the keyboard says.
struct Raw<'a> {
    /// The name GPUI gives it: the character with Shift, or `pageup`.
    key: &'a str,
    mods: Mods,
    unshifted: Option<char>,
    /// Shift is a part of the character.
    shift_typed: bool,
    place: &'a str,
}

impl<'a> Raw<'a> {
    fn new(keystroke: &'a Keystroke, raw: Option<RawKey>, modifiers: Modifiers) -> Self {
        Self {
            key: &keystroke.key,
            mods: Mods {
                ctrl: modifiers.control,
                alt: modifiers.alt,
                shift: modifiers.shift,
                cmd: modifiers.platform,
            },
            unshifted: raw.and_then(|raw| raw.unshifted),
            shift_typed: raw.is_some_and(|raw| raw.consumed.shift),
            place: raw.map_or("", |raw| place_name(raw.code)),
        }
    }
}

impl Press {
    pub fn new(event: &KeyDownEvent, window: &Window) -> Self {
        let raw = gpui::raw_key();
        let modifiers = match raw {
            Some(_) => window.modifiers(),
            // Not from a keyboard, such as in a test.
            None => event.keystroke.modifiers,
        };
        Self {
            names: names(&Raw::new(&event.keystroke, raw, modifiers)),
            held: event.is_held,
        }
    }

    /// A character without a key: an input method wrote it, or it took two keys.
    pub fn written(character: char) -> Self {
        Self {
            names: vec![typing(Mods::default(), character)],
            held: false,
        }
    }

    /// Whether it belongs to what the user types, and does not look like a shortcut.
    pub fn is_plain(&self) -> bool {
        let mods = self.names[0].mods;
        !(mods.ctrl || mods.alt || mods.cmd)
    }

    /// Whether it can be a shortcut while the user writes in a field.
    pub fn can_leave_a_field(&self) -> bool {
        let first = &self.names[0];
        let is_function = matches!(first.name, Name::Named(name) if name.starts_with('f'));
        is_function || !self.is_plain()
    }

    pub fn is_escape(&self) -> bool {
        self.names[0].is_plain_escape()
    }
}

fn names(raw: &Raw) -> Vec<Key> {
    let mut names = Vec::new();
    let mut add = |mods: Mods, name: Name| {
        let key = Key { mods, name };
        if !names.contains(&key) {
            names.push(key);
        }
    };
    let digit = digit(raw);
    let without_shift = Mods {
        shift: false,
        ..raw.mods
    };
    let typed = character(raw.key);
    match (named(gpui_name(raw.key)), digit) {
        (_, Some(digit)) => {
            // Shift on the keypad with Num Lock on gives `End`: it is still a 1.
            add(raw.mods, Name::Char(digit));
            add(raw.mods, Name::Place(format!("digit_{digit}")));
        }
        (Some(name), None) => add(raw.mods, name),
        _ => {}
    }
    if let Some(name) = special(raw, typed) {
        add(raw.mods, name);
    }
    // The third level of the layout types something else: the key is not its first character.
    let is_third_level = !raw.mods.shift
        && raw.unshifted.is_some_and(|first| first.is_ascii())
        && typed.is_some()
        && typed != raw.unshifted;
    let first = raw.unshifted.filter(char::is_ascii);
    if let Some(first) = first.filter(|_| !is_third_level) {
        add(raw.mods, Name::Char(first.to_ascii_lowercase()));
    }
    if let Some(typed) = typed {
        let Key { mods, name } = typing(raw.mods, typed);
        add(mods, name);
        // Shift makes other signs, but a capital letter is still the letter with Shift.
        if (raw.shift_typed || raw.unshifted.is_none()) && !typed.is_alphabetic() {
            add(without_shift, Name::Char(typed));
        }
        if typed == '+' {
            // A plus key of its own is the one that makes things larger.
            add(without_shift, Name::Char('='));
        }
    }
    if first.is_none()
        && let Some(character) = us_character(raw.place)
    {
        add(raw.mods, Name::Char(character));
    }
    if let Some(letter) = raw.unshifted.filter(|letter| !letter.is_ascii()) {
        add(raw.mods, Name::Char(letter));
    }
    if !raw.place.is_empty() {
        add(raw.mods, Name::Place(raw.place.to_owned()));
    }
    if names.is_empty() {
        let name = Name::Place("unidentified".to_owned());
        names.push(Key {
            mods: raw.mods,
            name,
        });
    }
    names
}

/// The key that types this character with these modifiers. A capital letter needs Shift.
fn typing(mut mods: Mods, character: char) -> Key {
    let mut small = character.to_lowercase();
    let name = match (small.next(), small.next()) {
        (Some(letter), None) => letter,
        _ => character,
    };
    mods.shift |= name != character;
    let name = Name::Char(name);
    Key { mods, name }
}

/// The digit it types, with Shift or without, or the one of its place. In that order: a virtual
/// keyboard can have any key at any place.
fn digit(raw: &Raw) -> Option<char> {
    if let Some(digit) = raw.place.strip_prefix("numpad_") {
        let mods = raw.mods;
        let digit = digit.chars().next().filter(char::is_ascii_digit)?;
        let is_shortcut = mods.ctrl || mods.alt || mods.cmd;
        return (character(raw.key) == Some(digit) || (is_shortcut && mods.shift)).then_some(digit);
    }
    let typed = character(raw.key).filter(char::is_ascii_digit);
    typed.or(raw.unshifted.filter(char::is_ascii_digit))
}

/// The name of a key that is known by its place only, and of a key of the keypad when Num Lock is
/// off.
fn special(raw: &Raw, typed: Option<char>) -> Option<Name> {
    if typed.is_some() {
        return None;
    }
    let name = match raw.place {
        "numpad_0" => "numpad_insert",
        "numpad_1" => "numpad_end",
        "numpad_2" => "numpad_down",
        "numpad_3" => "numpad_page_down",
        "numpad_4" => "numpad_left",
        "numpad_5" => "numpad_begin",
        "numpad_6" => "numpad_right",
        "numpad_7" => "numpad_home",
        "numpad_8" => "numpad_up",
        "numpad_9" => "numpad_page_up",
        "numpad_decimal" => "numpad_delete",
        place => place,
    };
    named(name)
}

/// The key when it is one character.
fn character(key: &str) -> Option<char> {
    let sign = match key {
        "add" => "+",
        "subtract" => "-",
        "multiply" => "*",
        "divide" => "/",
        "decimal" => ".",
        "equal" => "=",
        _ => key,
    };
    let mut characters = sign.chars();
    characters.next().filter(|_| characters.next().is_none())
}

/// Some keys have another name in GPUI.
fn gpui_name(key: &str) -> &str {
    match key {
        "menu" => "context_menu",
        "print" => "print_screen",
        _ => key,
    }
}

#[cfg(test)]
mod xkb_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// `keys` has the modifiers and what GPUI calls the key: `ctrl shift }`.
    fn press(keys: &str, unshifted: Option<char>, place: &str) -> Vec<String> {
        let mut parts: Vec<_> = keys.split(' ').collect();
        let key = parts.pop().unwrap();
        let mods = Mods {
            ctrl: parts.contains(&"ctrl"),
            alt: parts.contains(&"alt"),
            shift: parts.contains(&"shift"),
            cmd: parts.contains(&"cmd"),
        };
        let is_sign = !key.starts_with(|key: char| key.is_alphabetic());
        let names = names(&Raw {
            key,
            mods,
            unshifted,
            shift_typed: mods.shift && is_sign,
            place,
        });
        names.iter().map(ToString::to_string).collect()
    }

    fn is(names: &[String], key: &str) -> bool {
        names.contains(&Key::parse(key).unwrap().to_string())
    }

    #[test]
    fn a_us_keyboard_gives_the_key_without_shift() {
        let bracket = press("ctrl shift }", Some(']'), "bracket_right");
        assert_eq!(bracket[0], "ctrl+shift+]");
        assert!(is(&bracket, "ctrl+shift+[BracketRight]"));
        assert_eq!(press("alt d", Some('d'), "key_d")[0], "alt+d");
        assert_eq!(press("ctrl pageup", None, "page_up")[0], "ctrl+pageup");
        assert_eq!(press("shift tab", None, "tab")[0], "shift+tab");
    }

    #[test]
    fn digits_are_found_on_every_layout() {
        let us = press("ctrl shift @", Some('2'), "digit_2");
        let french = press("ctrl shift 2", Some('é'), "digit_2");
        let virtual_keyboard = press("ctrl shift 2", Some('2'), "escape");
        for names in [&us, &french, &virtual_keyboard] {
            assert!(is(names, "ctrl+shift+[Digit2]"), "{names:?}");
        }
        assert!(is(&press("ctrl à", Some('à'), "digit_0"), "ctrl+0"));
    }

    #[test]
    fn the_keypad_has_digits_too() {
        for key in ["end", "1"] {
            let names = press(&format!("ctrl shift {key}"), None, "numpad_1");
            assert_eq!(names[0], "ctrl+shift+1");
            assert!(is(&names, "ctrl+shift+[Digit1]"));
        }
        assert_eq!(press("shift end", None, "numpad_1")[0], "shift+end");
        assert!(is(&press("ctrl add", None, "numpad_add"), "ctrl+="));
    }

    #[test]
    fn a_sign_works_where_the_layout_has_it() {
        // German: Shift and 7, and a plus key.
        assert!(is(&press("alt shift /", Some('7'), "digit_7"), "alt+/"));
        assert!(is(&press("ctrl +", Some('+'), "bracket_right"), "ctrl+="));
        // French: AltGr and 5.
        assert!(is(&press("ctrl [", Some('('), "digit_5"), "ctrl+["));
    }

    #[test]
    fn russian_letters_use_their_place() {
        let names = press("ctrl shift >", Some('ю'), "period");
        assert!(is(&names, "ctrl+shift+."));
        assert!(is(&press("alt e", Some('у'), "key_e"), "alt+e"));
    }

    #[test]
    fn a_character_of_alt_gr_is_not_the_key_under_it() {
        let euro = press("€", Some('e'), "key_e");
        assert!(!is(&euro, "e"), "{euro:?}");
        let at = press("@", Some('q'), "key_q");
        assert!(is(&at, "@") && !is(&at, "q"));
    }
}
