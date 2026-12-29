//! The names of keys on real layouts, as xkb knows them.

use super::*;
use xkbcommon::xkb;

const SHIFT: u32 = 42;
const CTRL: u32 = 29;
const ALT: u32 = 56;
const ALT_GR: u32 = 100;

/// What the key at this place is called while the others are held, by evdev code.
fn press(layout: &str, held: &[u32], code: u32) -> (Keystroke, Vec<Key>) {
    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    let flags = xkb::KEYMAP_COMPILE_NO_FLAGS;
    let keymap =
        xkb::Keymap::new_from_names(&context, "evdev", "pc105", layout, "", None, flags).unwrap();
    let mut state = xkb::State::new(&keymap);
    let keycode = |code: u32| xkb::Keycode::new(code + 8);
    for code in held {
        state.update_key(keycode(*code), xkb::KeyDirection::Down);
    }
    let (keystroke, raw) = gpui_linux::key_from_xkb(&state, keycode(code));
    let is_held = |code| held.contains(&code);
    let modifiers = Modifiers {
        control: is_held(CTRL),
        alt: is_held(ALT),
        shift: is_held(SHIFT),
        ..Modifiers::default()
    };
    let names = names(&Raw::new(&keystroke, Some(raw), modifiers));
    (keystroke, names)
}

#[track_caller]
fn check(layout: &str, held: &[u32], code: u32, expected: &str, is_name: bool) {
    let (_, names) = press(layout, held, code);
    let key = Key::parse(expected).unwrap();
    assert_eq!(
        names.contains(&key),
        is_name,
        "{layout} {expected}: {names:?}"
    );
}

#[test]
fn a_letter_with_shift_is_never_the_letter_without() {
    let mut count = 0;
    for layout in ["us", "fr", "de"] {
        for code in (16..=27).chain(30..=41).chain(43..=53) {
            for held in [&[SHIFT][..], &[ALT, SHIFT], &[CTRL, SHIFT]] {
                let (keystroke, names) = press(layout, held, code);
                if keystroke
                    .key
                    .starts_with(|key: char| key.is_ascii_lowercase())
                    && keystroke.key.len() == 1
                {
                    let has_shift = names.iter().all(|name| name.mods.shift);
                    assert!(has_shift, "{layout} {held:?} {code}: {names:?}");
                    count += 1;
                }
            }
        }
    }
    assert_eq!(count, 3 * 3 * 26);
}

#[test]
fn letters_are_found_where_the_layout_has_them() {
    // The key W of a French keyboard is at the place of Z, and the Y of a German one too.
    for (layout, code, name) in [("us", 17, "w"), ("fr", 44, "w"), ("de", 44, "y")] {
        check(layout, &[ALT], code, &format!("alt+{name}"), true);
        check(
            layout,
            &[ALT, SHIFT],
            code,
            &format!("alt+shift+{name}"),
            true,
        );
        check(layout, &[SHIFT], code, &format!("shift+{name}"), true);
    }
}

#[test]
fn a_digit_is_found_with_shift_and_without() {
    for layout in ["us", "fr", "de"] {
        check(layout, &[CTRL], 3, "ctrl+2", true);
        check(layout, &[CTRL, SHIFT], 3, "ctrl+shift+2", true);
        check(layout, &[CTRL, SHIFT], 3, "ctrl+shift+[Digit2]", true);
    }
    // Only a French keyboard needs Shift to type it.
    check("fr", &[SHIFT], 3, "2", true);
    check("us", &[SHIFT], 3, "2", false);
    check("de", &[SHIFT], 3, "2", false);
}

#[test]
fn a_sign_is_found_with_the_shift_it_needs() {
    // The place of the slash: a key of its own, Shift and `:`, Shift and 7.
    for (layout, held, code) in [
        ("us", &[ALT][..], 53),
        ("fr", &[ALT, SHIFT], 52),
        ("de", &[ALT, SHIFT], 8),
    ] {
        check(layout, held, code, "alt+/", true);
    }
    for (layout, held, code) in [
        ("us", &[SHIFT][..], 5),
        ("fr", &[], 27),
        ("de", &[SHIFT], 5),
    ] {
        check(layout, held, code, "$", true);
    }
    check("us", &[CTRL, SHIFT], 27, "ctrl+shift+]", true);
    check("us", &[CTRL, SHIFT], 27, "ctrl+]", false);
    check("de", &[CTRL], 27, "ctrl+=", true);
    check("fr", &[CTRL, ALT_GR], 6, "ctrl+[", true);
}

#[test]
fn a_capital_letter_of_an_input_method_has_shift() {
    let names = |character| Press::written(character).names;
    assert_eq!(names('G'), [Key::parse("shift+g").unwrap()]);
    assert_eq!(names('É'), [Key::parse("shift+é").unwrap()]);
    assert_eq!(names('g'), [Key::parse("g").unwrap()]);
    assert_eq!(names('$'), [Key::parse("$").unwrap()]);

    // One ASCII letter comes as a key without a keyboard.
    let keystroke = Keystroke {
        key: "G".to_owned(),
        key_char: Some("G".to_owned()),
        ..Keystroke::default()
    };
    let raw = Raw::new(&keystroke, None, Modifiers::default());
    assert_eq!(super::names(&raw), [Key::parse("shift+g").unwrap()]);
}

#[test]
fn keys_without_character_have_names() {
    for (code, name) in [
        (158, "browser_back"),
        (164, "media_play_pause"),
        (115, "audio_volume_up"),
        (89, "[IntlRo]"),
        (72, "numpad_up"),
        (72, "up"),
        (103, "up"),
    ] {
        check("us", &[], code, name, true);
    }
    check("us", &[], 103, "numpad_up", false);
}
