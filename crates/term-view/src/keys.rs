//! From the keys of the window to the ones of the server.

use std::borrow::Cow;

use gpui::{Capslock, Keystroke, Modifiers, RawKey};
use rex_client::{Key, KeyAction, Mods};

/// The name of a key. It comes from its place, except when the layout puts something else there:
/// Escape on Caps Lock, or the made-up keys of programs that type for the user.
fn name(raw: RawKey, keystroke: Option<&Keystroke>) -> Cow<'static, str> {
    let place = place_name(raw.code);
    let Some(keystroke) = keystroke else {
        return place.into();
    };
    if place.starts_with("numpad_") {
        return place.into();
    }
    if let Some(name) = function_name(&keystroke.key) {
        return name;
    }
    match raw.unshifted {
        Some(_) if types_text(place) => place.into(),
        Some(letter @ 'a'..='z') => format!("key_{letter}").into(),
        Some(digit @ '0'..='9') => format!("digit_{digit}").into(),
        Some(_) => UNIDENTIFIED.into(),
        None if types_text(place) => UNIDENTIFIED.into(),
        None => place.into(),
    }
}

/// The keys that do the same on every layout.
fn function_name(key: &str) -> Option<Cow<'static, str>> {
    Some(match key {
        "enter" | "escape" | "tab" | "backspace" | "delete" | "insert" | "home" | "end"
        | "space" => key.to_string().into(),
        "left" | "right" | "up" | "down" => format!("arrow_{key}").into(),
        "pageup" => "page_up".into(),
        "pagedown" => "page_down".into(),
        _ => {
            let number: u8 = key.strip_prefix('f')?.parse().ok()?;
            (1..=24).contains(&number).then(|| key.to_string().into())?
        }
    })
}

fn types_text(place: &str) -> bool {
    const SIGNS: [&str; 13] = [
        "minus",
        "equal",
        "bracket_left",
        "bracket_right",
        "semicolon",
        "quote",
        "backquote",
        "backslash",
        "comma",
        "period",
        "slash",
        "intl_backslash",
        "intl_ro",
    ];
    place.starts_with("key_") || place.starts_with("digit_") || SIGNS.contains(&place)
}

const UNIDENTIFIED: &str = "unidentified";

/// The names of the keys, by evdev code. They say where a key is, whatever its letter.
pub fn place_name(code: u32) -> &'static str {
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
        113 => "audio_volume_mute",
        114 => "audio_volume_down",
        115 => "audio_volume_up",
        116 => "power",
        117 => "numpad_equal",
        119 => "pause",
        121 => "numpad_comma",
        124 => "intl_yen",
        125 => "meta_left",
        126 => "meta_right",
        127 => "context_menu",
        128 => "browser_stop",
        133 => "copy",
        135 => "paste",
        137 => "cut",
        138 => "help",
        140 => "launch_app_2",
        142 => "sleep",
        143 => "wake_up",
        144 => "launch_app_1",
        155 | 215 => "launch_mail",
        156 => "browser_favorites",
        158 => "browser_back",
        159 => "browser_forward",
        161 => "eject",
        163 => "media_track_next",
        164 => "media_play_pause",
        165 => "media_track_previous",
        166 => "media_stop",
        171 | 226 => "media_select",
        172 => "browser_home",
        173 => "browser_refresh",
        183..=194 => FROM_183[code as usize - 183],
        217 => "browser_search",
        _ => "",
    };
    if name.is_empty() {
        "unidentified"
    } else {
        name
    }
}

pub fn is_modifier(raw: RawKey) -> bool {
    const SIDES: [&str; 4] = ["shift_", "control_", "alt_", "meta_"];
    let place = place_name(raw.code);
    place.ends_with("_lock") || SIDES.iter().any(|side| place.starts_with(side))
}

/// What the keyboard says about a key, for the server. A modifier has no keystroke.
pub fn key(
    raw: RawKey,
    keystroke: Option<&Keystroke>,
    modifiers: Modifiers,
    capslock: Capslock,
    action: KeyAction,
) -> Key {
    Key {
        key: name(raw, keystroke),
        mods: Mods {
            caps_lock: capslock.on,
            num_lock: raw.num_lock,
            ..mods(modifiers)
        },
        consumed_mods: mods(raw.consumed),
        text: keystroke.map(text).unwrap_or_default(),
        unshifted_codepoint: raw.unshifted.map_or(0, u32::from),
        composing: false,
        action,
    }
}

/// What the key typed. With Control it types nothing, but the server needs its character: without
/// the Kitty protocol, it would send nothing for some, such as Ctrl+/ and Ctrl+Shift+P.
fn text(keystroke: &Keystroke) -> String {
    if let Some(text) = &keystroke.key_char {
        return text.clone();
    }
    let modifiers = keystroke.modifiers;
    if !modifiers.control || keystroke.key.chars().count() != 1 {
        String::new()
    } else if modifiers.shift {
        keystroke.key.to_uppercase()
    } else {
        keystroke.key.clone()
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
            (115, "audio_volume_up"),
            (158, "browser_back"),
            (164, "media_play_pause"),
            (500, "unidentified"),
        ];
        for (code, expected) in expected {
            assert_eq!(place_name(code), expected, "code {code}");
        }
    }

    #[test]
    fn the_layout_can_move_keys() {
        let named = |code, key: &str, unshifted| {
            let raw = RawKey {
                code,
                pressed: true,
                unshifted,
                consumed: Modifiers::default(),
                num_lock: false,
            };
            let keystroke = Keystroke {
                key: key.into(),
                ..Default::default()
            };
            name(raw, Some(&keystroke))
        };
        // A French keyboard types "a" where others type "q": the place wins.
        assert_eq!(named(16, "a", Some('a')), "key_q");
        // Escape on Caps Lock.
        assert_eq!(named(58, "escape", None), "escape");
        // A program that types gives any code to any character.
        assert_eq!(named(1, "c", Some('c')), "key_c");
        assert_eq!(named(1, "é", Some('é')), "unidentified");
        assert_eq!(named(9, "enter", None), "enter");
        assert_eq!(named(96, "enter", None), "numpad_enter");
        assert_eq!(named(3, "f12", None), "f12");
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
