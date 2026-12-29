//! What the user does in a block. The server encodes it for the program's current modes.

use std::borrow::Cow;

use serde::{Serialize, Serializer};
use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    Key(Key),
    /// Text from an input method, or a dead key that made one character.
    Text(String),
    /// The server adds the bracketed paste markers when the program wants them.
    Paste(String),
    Mouse(Mouse),
    Wheel(Wheel),
    /// The block's pane got or lost the keyboard.
    Focus(bool),
}

/// One key, as the keyboard reported it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Key {
    /// The physical key: its W3C code in snake case, such as `key_c`, `digit_1`, `arrow_up`,
    /// `enter`. `unidentified` for any other.
    pub key: Cow<'static, str>,
    pub mods: Mods,
    /// The modifiers the layout used to make `text`, such as shift for a capital letter.
    pub consumed_mods: Mods,
    /// What the key typed. Empty for arrows, modifiers and shortcuts.
    pub text: String,
    /// The character of the key without shift, on the user's layout. 0 if none.
    pub unshifted_codepoint: u32,
    /// True while a dead key or an input method is not finished.
    pub composing: bool,
    pub action: KeyAction,
}

impl Key {
    /// A key press without modifiers or text. Set the other fields as needed.
    pub fn press(key: impl Into<Cow<'static, str>>) -> Self {
        Key {
            key: key.into(),
            mods: Mods::default(),
            consumed_mods: Mods::default(),
            text: String::new(),
            unshifted_codepoint: 0,
            composing: false,
            action: KeyAction::Press,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyAction {
    Press,
    Repeat,
    Release,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub super_key: bool,
    pub caps_lock: bool,
    pub num_lock: bool,
}

impl Serialize for Mods {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut names = Vec::new();
        for (on, name) in [
            (self.shift, "shift"),
            (self.ctrl, "ctrl"),
            (self.alt, "alt"),
            (self.super_key, "super"),
            (self.caps_lock, "caps_lock"),
            (self.num_lock, "num_lock"),
        ] {
            if on {
                names.push(name);
            }
        }
        serializer.serialize_str(&names.join("+"))
    }
}

/// `x` and `y` are cells, from 0 at the top left.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Mouse {
    pub action: MouseAction,
    /// `None` for a move with no button down.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub button: Option<MouseButton>,
    pub x: u32,
    pub y: u32,
    /// The place in pixels, for programs that ask for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pixel: Option<Pixel>,
    pub mods: Mods,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Pixel {
    pub x: u32,
    pub y: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseAction {
    Press,
    Motion,
    Release,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    Left,
    Middle,
    Right,
}

/// A negative `delta_y` goes up. A program that reports the mouse gets one report for each event,
/// whatever the size of the delta: send one event for each line.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Wheel {
    pub x: u32,
    pub y: u32,
    pub delta_x: f64,
    pub delta_y: f64,
    pub mods: Mods,
}

impl Input {
    /// The `event` argument of `block.event`.
    pub(crate) fn to_event(&self) -> Value {
        match self {
            Input::Key(key) => json!({"type": "key", "payload": key}),
            Input::Text(text) => {
                let key = Key {
                    text: text.clone(),
                    ..Key::press("unidentified")
                };
                json!({"type": "key", "payload": key})
            }
            Input::Paste(text) => json!({"type": "paste", "payload": {"text": text}}),
            Input::Mouse(mouse) => json!({"type": "mouse", "payload": mouse}),
            Input::Wheel(wheel) => json!({"type": "wheel", "payload": wheel}),
            Input::Focus(focused) => {
                let action = if *focused { "in" } else { "out" };
                json!({"type": "focus", "payload": {"action": action}})
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_has_every_field_the_server_wants() {
        let key = Key {
            mods: Mods {
                ctrl: true,
                shift: true,
                ..Mods::default()
            },
            unshifted_codepoint: 'c' as u32,
            ..Key::press("key_c")
        };
        let expected = json!({"type": "key", "payload": {
            "key": "key_c", "mods": "shift+ctrl", "consumed_mods": "", "text": "",
            "unshifted_codepoint": 99, "composing": false, "action": "press",
        }});
        assert_eq!(Input::Key(key).to_event(), expected);
    }

    #[test]
    fn a_move_without_a_button_leaves_it_out() {
        let mouse = Mouse {
            action: MouseAction::Motion,
            button: None,
            x: 3,
            y: 4,
            pixel: None,
            mods: Mods::default(),
        };
        let expected = json!({"action": "motion", "x": 3, "y": 4, "mods": ""});
        assert_eq!(Input::Mouse(mouse).to_event()["payload"], expected);
    }
}
