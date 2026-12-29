//! What the next key can do, one row for each thing. No window here.

use crate::actions::{self, Call};
use crate::keymap::{Binding, Key, Keymap, Name};
use serde_json::Value;

/// In the order of the keys H, J, K and L.
const SIDES: [&str; 4] = ["left", "down", "up", "right"];

/// Shortcuts that do the same, or the same toward each side.
#[derive(Debug, PartialEq)]
pub struct Row<'a> {
    pub call: Call,
    pub keys: String,
    pub first: &'a Binding,
}

/// The shortcuts that go on from these keys, in the order they were written. The first places are
/// above the others: what one of them does with a key hides what the next ones do.
pub fn next<'a>(keymap: &'a Keymap, places: &[Option<&str>], pressed: &[Key]) -> Vec<&'a Binding> {
    let mut found: Vec<&Binding> = Vec::new();
    for place in places {
        for binding in keymap.on(pressed, *place) {
            let hides = |other: &&Binding| {
                other.keys.starts_with(&binding.keys) || binding.keys.starts_with(&other.keys)
            };
            if binding.keys.len() > pressed.len() && !found.iter().any(hides) {
                found.push(binding);
            }
        }
    }
    found.reverse();
    found
}

/// `pressed`: how many keys were pressed before.
pub fn rows<'a>(bindings: &[&'a Binding], pressed: usize) -> Vec<Row<'a>> {
    let mut rows: Vec<Row> = Vec::new();
    let mut done: Vec<&Binding> = Vec::new();
    for binding in bindings {
        if done.contains(binding) {
            continue;
        }
        if let Some((call, sides)) = all_sides(binding, bindings) {
            let keys = sides.map(|side| &side.keys[pressed..]);
            done.extend(sides);
            rows.push(Row {
                call,
                keys: together(keys),
                first: binding,
            });
            continue;
        }
        let keys = spelled(&binding.keys[pressed..]);
        let call = binding.call();
        // Functions of init.lua all have the same name.
        let is_same = |row: &&mut Row| row.call == call && row.first.source == binding.source;
        match rows.iter_mut().find(is_same) {
            Some(row) => row.keys = format!("{} {keys}", row.keys),
            None => rows.push(Row {
                call,
                keys,
                first: binding,
            }),
        }
    }
    rows
}

/// The same action toward the four sides.
fn all_sides<'a>(binding: &Binding, all: &[&'a Binding]) -> Option<(Call, [&'a Binding; 4])> {
    let (call, _) = without_side(binding)?;
    let toward = |side: &str| {
        let wanted = Some((call.clone(), side.to_owned()));
        let mut all = all.iter().copied();
        all.find(|other| without_side(other) == wanted)
    };
    let [left, down, up, right] = SIDES.map(toward);
    let sides = [left?, down?, up?, right?];
    Some((call, sides))
}

/// `pane.focus.left` and `pane.focus` with the argument `left` say the same.
fn without_side(binding: &Binding) -> Option<(Call, String)> {
    let mut call = binding.call();
    if let Some(Value::String(side)) = call.args.0.remove("direction") {
        return Some((call, side));
    }
    let (name, side) = binding.action.rsplit_once('.')?;
    let is_side = SIDES.contains(&side) && actions::find(name).is_some();
    is_side.then(|| {
        call.name = name.to_owned().into();
        (call, side.to_owned())
    })
}

/// The keys of the four sides: `hjkl`, or `Shift+←↓↑→`.
fn together(sides: [&[Key]; 4]) -> String {
    let [first, ..] = sides[0] else {
        return String::new();
    };
    let is_short = |keys: &&[Key]| {
        let mut names = keys.iter().map(|key| short_name(&key.name));
        let is_one = names.next().is_some_and(|name| name.chars().count() == 1);
        is_one && keys.len() == 1 && keys[0].mods == first.mods
    };
    if !sides.iter().all(is_short) {
        return sides.map(spelled).join(" ");
    }
    let names = sides.map(|keys| short_name(&keys[0].name));
    first.mods.readable() + &names.concat()
}

pub fn spelled(keys: &[Key]) -> String {
    let keys: Vec<_> = keys.iter().map(short).collect();
    keys.join(" ")
}

/// Letters are small when they are alone: a capital would ask for Shift.
fn short(key: &Key) -> String {
    let name = short_name(&key.name);
    let is_letter = name.chars().count() == 1;
    match key.mods.readable() {
        mods if mods.is_empty() => name,
        mods if is_letter => mods + &name.to_uppercase(),
        mods => mods + &name,
    }
}

fn short_name(name: &Name) -> String {
    match name {
        Name::Named("left") => "←".to_owned(),
        Name::Named("down") => "↓".to_owned(),
        Name::Named("up") => "↑".to_owned(),
        Name::Named("right") => "→".to_owned(),
        Name::Named(_) => name.readable(),
        Name::Char(_) | Name::Place(_) => name.readable().to_lowercase(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::binding;

    /// From the last one written, as the server gives them.
    fn keymap(shortcuts: &[(&str, &str)]) -> Keymap {
        let bindings = shortcuts.iter().rev();
        Keymap {
            bindings: bindings
                .map(|(keys, action)| binding(keys, action))
                .collect(),
            ..Keymap::default()
        }
    }

    fn shown(keymap: &Keymap, places: &[Option<&str>], pressed: &str) -> Vec<(String, String)> {
        let pressed = Key::parse_all(pressed).unwrap_or_default();
        let next = next(keymap, places, &pressed);
        let rows = rows(&next, pressed.len()).into_iter();
        rows.map(|row| (row.call.name.to_string(), row.keys))
            .collect()
    }

    fn pairs(rows: &[(&str, &str)]) -> Vec<(String, String)> {
        let pair = |(name, keys): &(&str, &str)| ((*name).to_owned(), (*keys).to_owned());
        rows.iter().map(pair).collect()
    }

    #[test]
    fn a_sequence_shows_what_comes_next() {
        let keymap = keymap(&[
            ("ctrl+b>c", "client.tab.new"),
            ("ctrl+b>shift+5", "pane.split"),
            ("ctrl+b>ctrl+x>k", "pane.close"),
            ("ctrl+b>t", "client.tab.new"),
            ("ctrl+x>q", "pane.zoom"),
        ]);
        let expected = [
            ("client.tab.new", "c t"),
            ("pane.split", "Shift+5"),
            ("pane.close", "Ctrl+X k"),
        ];
        assert_eq!(shown(&keymap, &[None], "ctrl+b"), pairs(&expected));
    }

    #[test]
    fn the_four_sides_share_a_row() {
        let all = keymap(&[
            ("a>h", "pane.focus.left"),
            ("a>l", "pane.focus.right"),
            ("a>k", "pane.focus.up"),
            ("a>j", "pane.focus.down"),
            ("a>z", "pane.zoom"),
        ]);
        let expected = [("pane.focus", "hjkl"), ("pane.zoom", "z")];
        assert_eq!(shown(&all, &[None], "a"), pairs(&expected));
        let arrows = keymap(&[
            ("a>shift+left", "pane.focus.left"),
            ("a>shift+right", "pane.focus.right"),
            ("a>shift+up", "pane.focus.up"),
            ("a>shift+down", "pane.focus.down"),
        ]);
        assert_eq!(
            shown(&arrows, &[None], "a"),
            pairs(&[("pane.focus", "Shift+←↓↑→")])
        );
        let two = keymap(&[("a>h", "pane.focus.left"), ("a>l", "pane.focus.right")]);
        assert_eq!(shown(&two, &[None], "a").len(), 2);
    }

    #[test]
    fn a_mode_hides_the_same_keys_under_it() {
        let keymap = keymap(&[
            ("a>x", "pane.close"),
            ("a>y", "pane.zoom"),
            ("work/a>x", "session.new"),
        ]);
        let expected = [("pane.zoom", "y"), ("session.new", "x")];
        assert_eq!(shown(&keymap, &[Some("work"), None], "a"), pairs(&expected));
    }
}
