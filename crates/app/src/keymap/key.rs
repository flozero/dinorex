//! One key of a shortcut, as `init.lua` and the server write it: `ctrl+shift+]`.
//!
//! The character is the one without Shift, on the layout of the user. `[KeyD]` is a place on the
//! keyboard, whatever its character.

use std::fmt;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Mods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// The Command key of a Mac, or the Super key.
    pub cmd: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Name {
    Char(char),
    /// A key without character, by one of `NAMES`, `FUNCTION_KEYS` or `SPECIAL_KEYS`.
    Named(&'static str),
    /// A place, by the name that Rex gives it: `key_d`.
    Place(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub mods: Mods,
    pub name: Name,
}

/// The keys without character, by the names of the server, then what people read.
const NAMES: [(&str, &str); 21] = [
    ("enter", "Enter"),
    ("esc", "Esc"),
    ("tab", "Tab"),
    ("space", "Space"),
    ("backspace", "Backspace"),
    ("delete", "Delete"),
    ("insert", "Insert"),
    ("home", "Home"),
    ("end", "End"),
    ("pageup", "Page Up"),
    ("pagedown", "Page Down"),
    ("left", "Left"),
    ("right", "Right"),
    ("up", "Up"),
    ("down", "Down"),
    ("caps_lock", "Caps Lock"),
    ("context_menu", "Menu"),
    ("print_screen", "Print Screen"),
    ("copy", "Copy"),
    ("cut", "Cut"),
    ("paste", "Paste"),
];

const FUNCTION_KEYS: [&str; 24] = [
    "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12", "f13", "f14", "f15",
    "f16", "f17", "f18", "f19", "f20", "f21", "f22", "f23", "f24",
];

/// The signs of a US keyboard, by place.
const SIGNS: [(&str, char); 11] = [
    ("minus", '-'),
    ("equal", '='),
    ("bracket_left", '['),
    ("bracket_right", ']'),
    ("backslash", '\\'),
    ("semicolon", ';'),
    ("quote", '\''),
    ("backquote", '`'),
    ("comma", ','),
    ("period", '.'),
    ("slash", '/'),
];

/// Their names and their places are the same.
const SPECIAL_KEYS: [&str; 34] = [
    "browser_back",
    "browser_forward",
    "browser_home",
    "browser_refresh",
    "browser_search",
    "browser_stop",
    "browser_favorites",
    "media_play_pause",
    "media_stop",
    "media_track_next",
    "media_track_previous",
    "media_select",
    "audio_volume_up",
    "audio_volume_down",
    "audio_volume_mute",
    "launch_mail",
    "eject",
    "help",
    "sleep",
    "pause",
    "intl_backslash",
    "intl_ro",
    "intl_yen",
    // The keypad with Num Lock off.
    "numpad_up",
    "numpad_down",
    "numpad_left",
    "numpad_right",
    "numpad_home",
    "numpad_end",
    "numpad_page_up",
    "numpad_page_down",
    "numpad_insert",
    "numpad_delete",
    "numpad_begin",
];

/// A key without character.
pub fn named(name: &str) -> Option<Name> {
    let name = match name {
        "escape" => "esc",
        "return" => "enter",
        _ => name,
    };
    let known = NAMES.iter().map(|(known, _)| *known);
    let known = known.chain(FUNCTION_KEYS).chain(SPECIAL_KEYS);
    known
        .into_iter()
        .find(|known| *known == name)
        .map(Name::Named)
}

/// What this place types on a US keyboard.
pub fn us_character(place: &str) -> Option<char> {
    let after = |start: &str| place.strip_prefix(start)?.chars().next();
    let sign = SIGNS.iter().find(|(name, _)| *name == place);
    let sign = sign.map(|(_, sign)| *sign);
    after("key_").or_else(|| after("digit_")).or(sign)
}

/// The place of this character on a US keyboard.
pub fn us_place(character: char) -> Option<String> {
    let sign = SIGNS.iter().find(|(_, sign)| *sign == character);
    match character {
        'a'..='z' => Some(format!("key_{character}")),
        '0'..='9' => Some(format!("digit_{character}")),
        _ => sign.map(|(name, _)| (*name).to_owned()),
    }
}

impl Mods {
    /// Before the name of a key: `Ctrl+Shift+`.
    pub fn readable(self) -> String {
        let mods = [
            (self.ctrl, "Ctrl+"),
            (self.alt, "Alt+"),
            (self.shift, "Shift+"),
            (self.cmd, "Super+"),
        ];
        let mods = mods.iter().filter(|(on, _)| *on);
        mods.map(|(_, name)| *name).collect()
    }
}

impl Name {
    pub fn readable(&self) -> String {
        match self {
            Self::Char(character) => character.to_uppercase().to_string(),
            Self::Named(name) => {
                let known = NAMES.iter().find(|(known, _)| known == name);
                known.map_or_else(|| words(name), |(_, text)| (*text).to_owned())
            }
            Self::Place(place) => match us_character(place) {
                Some(character) => character.to_uppercase().to_string(),
                None => words(place),
            },
        }
    }
}

/// `media_stop` is read as `Media Stop`.
fn words(name: &str) -> String {
    let capital = |word: &str| word[..1].to_uppercase() + &word[1..];
    let words: Vec<_> = name.split('_').map(capital).collect();
    words.join(" ")
}

impl Key {
    /// `None` for a key this version does not know.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim().to_lowercase();
        // `ctrl++` is the plus key.
        let (mods, name) = match text.strip_suffix('+') {
            Some(mods) => (mods.strip_suffix('+').unwrap_or(mods), "+"),
            None => text.rsplit_once('+').unwrap_or(("", &text)),
        };
        let mut key = Self {
            mods: Mods::default(),
            name: parse_name(name)?,
        };
        for part in mods.split('+').filter(|part| !part.is_empty()) {
            match part.trim() {
                "ctrl" | "control" => key.mods.ctrl = true,
                "alt" | "opt" | "option" => key.mods.alt = true,
                "shift" => key.mods.shift = true,
                "cmd" | "command" | "super" | "meta" | "win" => key.mods.cmd = true,
                _ => return None,
            }
        }
        Some(key)
    }

    /// `ctrl+b>c` is two keys, pressed one after the other.
    pub fn parse_all(text: &str) -> Option<Vec<Self>> {
        let mut keys = Vec::new();
        let mut rest = text;
        while let Some(end) = end_of_first(rest) {
            keys.push(Self::parse(&rest[..end])?);
            rest = &rest[end + 1..];
        }
        keys.push(Self::parse(rest)?);
        Some(keys)
    }

    /// As people read it: `Ctrl+Shift+Page Up`.
    pub fn readable(&self) -> String {
        self.mods.readable() + &self.name.readable()
    }

    /// The name of a key without character, when no modifier is held with it.
    pub fn plain_name(&self) -> Option<&'static str> {
        match self.name {
            Name::Named(name) if self.mods == Mods::default() => Some(name),
            _ => None,
        }
    }

    /// Whether the file of shortcuts can have this key: some are not on the lists of names.
    pub fn is_known(&self) -> bool {
        Self::parse(&self.to_string()).as_ref() == Some(self)
    }

    pub fn is_plain_escape(&self) -> bool {
        self.mods == Mods::default() && self.name == Name::Named("esc")
    }
}

/// What people read for keys pressed one after the other.
pub fn readable(keys: &[Key]) -> String {
    let keys: Vec<_> = keys.iter().map(Key::readable).collect();
    keys.join(" ")
}

/// Where the `>` after the first key of a sequence is. `>` is also a key, alone or after the `+` of
/// a modifier, and `+` is one too: `ctrl++>c` starts with Ctrl and plus.
fn end_of_first(text: &str) -> Option<usize> {
    let is_key = |at: usize| {
        let before = text[..at].trim();
        let has_plus_key = before == "+" || before.ends_with("++");
        before.is_empty() || (before.ends_with('+') && !has_plus_key)
    };
    let mut arrows = text.match_indices('>').map(|(at, _)| at);
    arrows.find(|at| !is_key(*at))
}

fn parse_name(name: &str) -> Option<Name> {
    if let Some(code) = name.strip_prefix('[')
        && let Some(code) = code.strip_suffix(']')
    {
        return place(code).map(Name::Place);
    }
    let mut characters = name.chars();
    match (characters.next(), characters.next()) {
        (Some(character), None) => Some(Name::Char(character)),
        _ => named(name),
    }
}

/// `KeyD`, in small letters, is `key_d` for Rex.
fn place(code: &str) -> Option<String> {
    const OTHERS: [&str; 25] = [
        "enter",
        "escape",
        "tab",
        "space",
        "backspace",
        "delete",
        "insert",
        "home",
        "end",
        "page_up",
        "page_down",
        "arrow_left",
        "arrow_right",
        "arrow_up",
        "arrow_down",
        "caps_lock",
        "context_menu",
        "print_screen",
        "numpad_enter",
        "numpad_add",
        "numpad_subtract",
        "numpad_multiply",
        "numpad_divide",
        "numpad_decimal",
        "numpad_equal",
    ];
    if let Some(letter) = code.strip_prefix("key") {
        return us_place(letter.chars().next().filter(char::is_ascii_lowercase)?);
    }
    for (start, name) in [("digit", "digit_"), ("numpad", "numpad_")] {
        if let Some(digit) = code.strip_prefix(start).filter(|digit| is_digit(digit)) {
            return Some(format!("{name}{digit}"));
        }
    }
    let signs = SIGNS.iter().map(|(name, _)| *name);
    let mut places = signs.chain(OTHERS).chain(FUNCTION_KEYS).chain(SPECIAL_KEYS);
    let found = places.find(|name| name.replace('_', "") == code);
    found.map(str::to_owned)
}

fn is_digit(text: &str) -> bool {
    text.len() == 1 && text.starts_with(|digit: char| digit.is_ascii_digit())
}

/// The spelling of the server. It must match exactly to remove a shortcut.
impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mods = [
            (self.mods.ctrl, "ctrl+"),
            (self.mods.alt, "alt+"),
            (self.mods.shift, "shift+"),
            (self.mods.cmd, "cmd+"),
        ];
        for (_, name) in mods.iter().filter(|(on, _)| *on) {
            f.write_str(name)?;
        }
        match &self.name {
            Name::Char(character) => write!(f, "{character}"),
            Name::Named(name) => f.write_str(name),
            Name::Place(place) => {
                let words = place.split('_');
                let capital = |word: &str| word[..1].to_uppercase() + &word[1..];
                write!(f, "[{}]", words.map(capital).collect::<String>())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(text: &str) -> Key {
        Key::parse(text).unwrap_or_else(|| panic!("{text} is not read"))
    }

    #[test]
    fn a_key_has_one_spelling() {
        let same = [
            ("Shift+CTRL+D", "ctrl+shift+d"),
            ("option+super+[KeyK]", "alt+cmd+[KeyK]"),
            ("control+escape", "ctrl+esc"),
            ("ctrl++", "ctrl++"),
            ("+", "+"),
            ("cmd+[Digit1]", "cmd+[Digit1]"),
            ("[ArrowLeft]", "[ArrowLeft]"),
            ("ctrl+[", "ctrl+["),
            ("shift+F12", "shift+f12"),
            ("ctrl+PageUp", "ctrl+pageup"),
            ("ctrl+Media_Stop", "ctrl+media_stop"),
            ("[IntlRo]", "[IntlRo]"),
        ];
        for (written, spelling) in same {
            assert_eq!(key(written).to_string(), spelling);
        }
    }

    #[test]
    fn unknown_keys_are_not_read() {
        for text in ["", "hyper+a", "ctrl+hoem", "[KeyÉ]", "[Bogus]", "ctrl+f25"] {
            assert_eq!(Key::parse(text), None, "{text}");
        }
    }

    #[test]
    fn sequences_are_cut_at_each_arrow() {
        let keys = |text| Key::parse_all(text).unwrap().len();
        assert_eq!(keys("ctrl+b>shift+5"), 2);
        assert_eq!(keys("ctrl+x>ctrl+k>s"), 3);
        assert_eq!(keys("ctrl+>"), 1);
        assert_eq!(keys("ctrl+b>>"), 2);
        assert_eq!(keys("ctrl+b > shift+> > +"), 3);
    }

    /// Whatever the recorder writes in the file must be read back.
    #[test]
    fn every_key_is_read_as_it_was_written() {
        let characters = (' '..='~').chain("éßıµ€яю≠".chars());
        let characters =
            characters.filter(|character| *character != ' ' && !character.is_uppercase());
        let names = NAMES.iter().map(|(name, _)| *name);
        let names = names.chain(FUNCTION_KEYS).chain(SPECIAL_KEYS);
        let names = names.map(Name::Named).chain(characters.map(Name::Char));
        let mods = [
            Mods::default(),
            Mods {
                ctrl: true,
                shift: true,
                ..Mods::default()
            },
        ];
        let keys: Vec<_> = names
            .flat_map(|name| {
                mods.map(|mods| Key {
                    mods,
                    name: name.clone(),
                })
            })
            .collect();
        for first in &keys {
            assert!(first.is_known(), "{first}");
            for second in &keys {
                let both = [first.clone(), second.clone()];
                let written = format!("{first}>{second}");
                assert_eq!(
                    Key::parse_all(&written).as_deref(),
                    Some(&both[..]),
                    "{written}"
                );
            }
        }
        for place in [
            "key_d",
            "digit_1",
            "numpad_7",
            "numpad_add",
            "intl_ro",
            "f5",
        ] {
            let name = Name::Place(place.to_owned());
            assert!(
                Key {
                    mods: mods[1],
                    name
                }
                .is_known(),
                "{place}"
            );
        }
    }

    #[test]
    fn a_key_without_a_name_is_not_known() {
        for name in [
            Name::Place("unidentified".to_owned()),
            Name::Place("launch_app_2".to_owned()),
            Name::Char(' '),
            Name::Char('İ'),
        ] {
            let mods = Mods {
                ctrl: true,
                ..Mods::default()
            };
            assert!(
                !Key {
                    mods,
                    name: name.clone()
                }
                .is_known(),
                "{name:?}"
            );
        }
    }

    #[test]
    fn people_read_names() {
        assert_eq!(key("ctrl+shift+pageup").readable(), "Ctrl+Shift+Page Up");
        assert_eq!(key("ctrl+shift+[Digit1]").readable(), "Ctrl+Shift+1");
        assert_eq!(key("alt+t").readable(), "Alt+T");
        assert_eq!(key("ctrl+f5").readable(), "Ctrl+F5");
        assert_eq!(key("media_stop").readable(), "Media Stop");
        let sequence = Key::parse_all("ctrl+b>c").unwrap();
        assert_eq!(readable(&sequence), "Ctrl+B C");
    }

    #[test]
    fn places_of_a_us_keyboard_are_known() {
        assert_eq!(us_character("bracket_left"), Some('['));
        assert_eq!(us_character("digit_7"), Some('7'));
        assert_eq!(us_character("enter"), None);
        assert_eq!(us_place('/').as_deref(), Some("slash"));
    }
}
