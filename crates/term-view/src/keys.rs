//! From the keys of the window to the ones of the server.

use std::borrow::Cow;

use gpui::{Capslock, Keystroke, Modifiers, RawKey};
use rex_client::{Key, KeyAction, Mods};

/// The names of the keys, by evdev code. They say where a key is, whatever its letter.
fn name(code: u32) -> &'static str {
    const FROM_1: [&str; 88] = [
        "escape",
        "digit_1",
        "digit_2",
        "digit_3",
        "digit_4",
        "digit_5",
        "digit_6",
        "digit_7",
        "digit_8",
        "digit_9",
        "digit_0",
        "minus",
        "equal",
        "backspace",
        "tab",
        "key_q",
        "key_w",
        "key_e",
        "key_r",
        "key_t",
        "key_y",
        "key_u",
        "key_i",
        "key_o",
        "key_p",
        "bracket_left",
        "bracket_right",
        "enter",
        "control_left",
        "key_a",
        "key_s",
        "key_d",
        "key_f",
        "key_g",
        "key_h",
        "key_j",
        "key_k",
        "key_l",
        "semicolon",
        "quote",
        "backquote",
        "shift_left",
        "backslash",
        "key_z",
        "key_x",
        "key_c",
        "key_v",
        "key_b",
        "key_n",
        "key_m",
        "comma",
        "period",
        "slash",
        "shift_right",
        "numpad_multiply",
        "alt_left",
        "space",
        "caps_lock",
        "f1",
        "f2",
        "f3",
        "f4",
        "f5",
        "f6",
        "f7",
        "f8",
        "f9",
        "f10",
        "num_lock",
        "scroll_lock",
        "numpad_7",
        "numpad_8",
        "numpad_9",
        "numpad_subtract",
        "numpad_4",
        "numpad_5",
        "numpad_6",
        "numpad_add",
        "numpad_1",
        "numpad_2",
        "numpad_3",
        "numpad_0",
        "numpad_decimal",
        "",
        "",
        "intl_backslash",
        "f11",
        "f12",
    ];
    const FROM_183: [&str; 12] = [
        "f13", "f14", "f15", "f16", "f17", "f18", "f19", "f20", "f21", "f22", "f23", "f24",
    ];
    let name = match code {
        1..=88 => FROM_1[code as usize - 1],
        89 => "intl_ro",
        92 => "convert",
        93 => "kana_mode",
        94 => "non_convert",
        96 => "numpad_enter",
        97 => "control_right",
        98 => "numpad_divide",
        99 => "print_screen",
        100 => "alt_right",
        102 => "home",
        103 => "arrow_up",
        104 => "page_up",
        105 => "arrow_left",
        106 => "arrow_right",
        107 => "end",
        108 => "arrow_down",
        109 => "page_down",
        110 => "insert",
        111 => "delete",
        117 => "numpad_equal",
        119 => "pause",
        121 => "numpad_comma",
        124 => "intl_yen",
        125 => "meta_left",
        126 => "meta_right",
        127 => "context_menu",
        183..=194 => FROM_183[code as usize - 183],
        _ => "",
    };
    if name.is_empty() {
        "unidentified"
    } else {
        name
    }
}

/// What the keyboard says about a key, for the server.
pub fn key(
    raw: RawKey,
    keystroke: Option<&Keystroke>,
    modifiers: Modifiers,
    capslock: Capslock,
    action: KeyAction,
) -> Key {
    Key {
        key: Cow::Borrowed(name(raw.code)),
        mods: Mods {
            caps_lock: capslock.on,
            num_lock: raw.num_lock,
            ..mods(modifiers)
        },
        consumed_mods: mods(raw.consumed),
        text: keystroke
            .and_then(|keystroke| keystroke.key_char.clone())
            .unwrap_or_default(),
        unshifted_codepoint: raw.unshifted.map_or(0, u32::from),
        composing: false,
        action,
    }
}

pub fn mods(modifiers: Modifiers) -> Mods {
    Mods {
        shift: modifiers.shift,
        ctrl: modifiers.control,
        alt: modifiers.alt,
        super_key: modifiers.platform,
        ..Mods::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_the_place_of_the_key() {
        let expected = [
            (1, "escape"),
            (11, "digit_0"),
            (16, "key_q"),
            (28, "enter"),
            (29, "control_left"),
            (41, "backquote"),
            (43, "backslash"),
            (50, "key_m"),
            (57, "space"),
            (59, "f1"),
            (68, "f10"),
            (69, "num_lock"),
            (82, "numpad_0"),
            (83, "numpad_decimal"),
            (84, "unidentified"),
            (86, "intl_backslash"),
            (88, "f12"),
            (194, "f24"),
            (103, "arrow_up"),
            (500, "unidentified"),
        ];
        for (code, expected) in expected {
            assert_eq!(name(code), expected, "code {code}");
        }
    }

    #[test]
    fn a_capital_letter_says_that_shift_made_it() {
        let shift = Modifiers {
            shift: true,
            ..Default::default()
        };
        let raw = RawKey {
            code: 30,
            pressed: true,
            unshifted: Some('a'),
            consumed: shift,
            num_lock: true,
        };
        let keystroke = Keystroke {
            modifiers: shift,
            key: "a".into(),
            key_char: Some("A".into()),
        };
        let key = key(
            raw,
            Some(&keystroke),
            shift,
            Capslock { on: false },
            KeyAction::Press,
        );
        assert_eq!((key.key.as_ref(), key.text.as_str()), ("key_a", "A"));
        assert_eq!(key.unshifted_codepoint, 'a' as u32);
        assert!(key.mods.shift && key.consumed_mods.shift && key.mods.num_lock);
    }
}
