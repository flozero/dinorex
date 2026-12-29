//! From the key of a shortcut to the one that the server sends to a program.
//!
//! No keyboard has pressed it: its character and its place are the ones of a US keyboard.

use super::key::{Key, Name, us_character, us_place};
use rex_client::KeyAction;

/// What Shift makes on a US keyboard, after each character.
const SHIFTED: &str = "1!2@3#4$5%6^7&8*9(0)-_=+[{]}\\|;:'\"`~,<.>/?";

impl Key {
    pub fn for_server(&self, action: KeyAction) -> rex_client::Key {
        let (name, character) = match &self.name {
            Name::Named(name) => (named_place(name), (*name == "space").then_some(' ')),
            Name::Place(place) => (place.clone(), us_character(place)),
            Name::Char(character) => {
                let place = us_place(without_shift(*character));
                let place = place.unwrap_or_else(|| "unidentified".to_owned());
                (place, Some(*character))
            }
        };
        let plain = character.map(without_shift);
        // `?` alone has Shift in it.
        let shift = self.mods.shift || character != plain;
        let text = plain.map(|plain| if shift { with_shift(plain) } else { plain });
        let mut key = rex_client::Key::press(name);
        key.action = action;
        key.mods.ctrl = self.mods.ctrl;
        key.mods.alt = self.mods.alt;
        key.mods.super_key = self.mods.cmd;
        key.mods.shift = shift;
        key.consumed_mods.shift = shift && text != plain;
        key.text = text.map(String::from).unwrap_or_default();
        key.unshifted_codepoint = plain.map_or(0, u32::from);
        key
    }
}

/// The name of the server for the place of a key without character.
fn named_place(name: &str) -> String {
    match name {
        "esc" => "escape".to_owned(),
        "pageup" => "page_up".to_owned(),
        "pagedown" => "page_down".to_owned(),
        "left" | "right" | "up" | "down" => format!("arrow_{name}"),
        _ => name.to_owned(),
    }
}

pub fn without_shift(character: char) -> char {
    let pairs: Vec<char> = SHIFTED.chars().collect();
    let mut pairs = pairs.chunks(2);
    let pair = pairs.find(|pair| pair[1] == character);
    pair.map_or(character, |pair| pair[0])
}

fn with_shift(character: char) -> char {
    let pairs: Vec<char> = SHIFTED.chars().collect();
    let mut pairs = pairs.chunks(2);
    match pairs.find(|pair| pair[0] == character) {
        Some(pair) => pair[1],
        None => character.to_uppercase().next().unwrap_or(character),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(key: &str) -> (String, String, String) {
        let key = Key::parse(key).unwrap().for_server(KeyAction::Press);
        let mods = serde_json::to_value(key.mods).unwrap();
        (
            key.key.into_owned(),
            mods.as_str().unwrap().to_owned(),
            key.text,
        )
    }

    #[test]
    fn a_key_has_a_place_and_a_text() {
        let expected = [
            ("a", ("key_a", "", "a")),
            ("shift+a", ("key_a", "shift", "A")),
            ("ctrl+c", ("key_c", "ctrl", "c")),
            ("?", ("slash", "shift", "?")),
            ("shift+[Digit5]", ("digit_5", "shift", "%")),
            ("enter", ("enter", "", "")),
            ("shift+pageup", ("page_up", "shift", "")),
            ("ctrl+left", ("arrow_left", "ctrl", "")),
            ("space", ("space", "", " ")),
            ("é", ("unidentified", "", "é")),
        ];
        for (key, (place, mods, text)) in expected {
            let expected = (place.to_owned(), mods.to_owned(), text.to_owned());
            assert_eq!(sent(key), expected, "{key}");
        }
    }
}
