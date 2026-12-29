//! Which shortcut a key runs: sequences and modes. No window and no server here.
//!
//! Give each press to [`Keys::press`] and do what the [`Step`] says.

use super::COPY_MODE;
use super::key::{Key, Mods, Name};
use super::merged::{Binding, DEFAULT, Keymap, Mode};
use super::press::Press;
use crate::actions::Args;

/// What to do with a key.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// It is not a shortcut: it goes where it would go without us.
    Pass,
    /// Nothing happens. It is a shortcut that cannot act now, or the mode ignores it.
    Ignore,
    /// It starts or continues a sequence.
    Wait,
    /// The sequence ends without a shortcut. What was typed since its start is text after all.
    GiveBack,
    Run(Box<Binding>),
}

/// Shows what a sequence waits for, so the sequence goes on.
const SHOW_HINTS: &str = "client.key_hints.show";

/// The state of the keys of a window.
#[derive(Clone, Debug, Default)]
pub struct Keys {
    /// The keys of a sequence that waits for the next one.
    pending: Vec<Key>,
    /// Those keys are all text, that the terminal gets if the sequence does not end.
    is_text: bool,
    /// The last one entered is the last.
    modes: Vec<Active>,
    /// What the key that is down did. `None` when it was not a shortcut.
    down: Option<Down>,
}

#[derive(Clone, Debug, PartialEq)]
struct Active {
    name: String,
    once: bool,
}

#[derive(Clone, Debug)]
struct Down(Option<Binding>);

/// Asks the app about the shortcuts.
pub trait Situation {
    fn is_available(&self, binding: &Binding) -> bool;
    /// Whether the action runs again and again while its key is held.
    fn repeats(&self, binding: &Binding) -> bool;
    /// Whether the user writes in a field of the app, or answers a question of it. Only keys that
    /// type nothing are shortcuts then, and the modes wait.
    fn is_in_field(&self) -> bool;
    /// Whether the terminal is in copy mode. Its keys are in the mode `copy`, under the modes of
    /// the window.
    fn is_copying(&self) -> bool;
    /// The mode of the keys of the list that is open, such as `palette`. They come before what the
    /// user types in its field.
    fn list_mode(&self) -> Option<&str>;
}

/// What the shortcuts of one place, a mode or outside of them, say about a key.
enum Found<'a> {
    Run(&'a Binding),
    /// The keys pressed until now, with this one.
    Wait(Vec<Key>),
    /// Shortcuts have this key, and none can act now.
    Busy,
    Nothing,
}

impl Keys {
    pub fn press(&mut self, press: &Press, keymap: &Keymap, now: &impl Situation) -> Step {
        if press.held {
            return self.hold(now);
        }
        let is_typing = now.is_in_field() && !press.can_leave_a_field();
        let step = match self.in_list(press, keymap, now) {
            Some(step) => step,
            None if is_typing && self.pending.is_empty() => Step::Pass,
            None => self.decide(press, keymap, now),
        };
        self.down = match &step {
            Step::Pass => None,
            Step::Run(binding) => Some(Down(Some(Binding::clone(binding)))),
            _ => Some(Down(None)),
        };
        step
    }

    /// The keys pressed in a sequence that is not finished.
    pub fn pending(&self) -> &[Key] {
        &self.pending
    }

    /// The places that hear the next key, the modes first. An exclusive mode is the last one.
    pub fn places<'a>(&'a self, keymap: &Keymap) -> Vec<Option<&'a str>> {
        let mut places = Vec::new();
        for active in self.modes.iter().rev() {
            places.push(Some(active.name.as_str()));
            if keymap.mode(&active.name).is_some_and(|mode| mode.exclusive) {
                return places;
            }
        }
        places.push(None);
        places
    }

    /// Whether the terminal keeps the keys of the sequence, in case they are text.
    pub fn is_text(&self) -> bool {
        self.is_text
    }

    /// The user does something else, such as going to another window.
    pub fn stop_sequence(&mut self) {
        self.pending.clear();
        self.is_text = false;
    }

    /// The mode entered last.
    pub fn mode(&self) -> Option<&str> {
        Some(&self.modes.last()?.name)
    }

    pub fn enter(&mut self, name: &str, once: bool) {
        self.modes.retain(|mode| mode.name != name);
        let name = name.to_owned();
        self.modes.push(Active { name, once });
    }

    pub fn exit(&mut self) {
        self.modes.pop();
    }

    pub fn exit_all(&mut self) {
        self.modes.clear();
    }

    /// Leaves the modes that a new keymap does not have.
    pub fn follow(&mut self, keymap: &Keymap) {
        self.modes.retain(|mode| keymap.mode(&mode.name).is_some());
        self.stop_sequence();
    }

    /// Whether text without keys, such as from an input method, must be ignored.
    pub fn ignores_text(&self, keymap: &Keymap) -> bool {
        let mut modes = self.modes.iter().filter_map(|mode| keymap.mode(&mode.name));
        modes.any(|mode| mode.exclusive)
    }

    /// The key is still down. It never does something else than the first time.
    fn hold(&self, now: &impl Situation) -> Step {
        match &self.down {
            None => Step::Pass,
            Some(Down(Some(binding))) if now.repeats(binding) && now.is_available(binding) => {
                Step::Run(Box::new(binding.clone()))
            }
            Some(_) => Step::Ignore,
        }
    }

    fn decide(&mut self, press: &Press, keymap: &Keymap, now: &impl Situation) -> Step {
        let modes = match now.is_in_field() {
            true => Vec::new(),
            false => self.modes.iter().rev().cloned().collect(),
        };
        for active in modes {
            let Some(mode) = keymap.mode(&active.name) else {
                continue;
            };
            let found = self.find(press, Some(&mode.name), keymap, now);
            let is_run = matches!(found, Found::Run(binding) if binding.action != SHOW_HINTS);
            if let Some(step) = self.take(found, press) {
                if is_run && active.once {
                    self.modes.retain(|other| *other != active);
                }
                return step;
            }
            if self.pending.is_empty() && press.is_escape() {
                self.modes.retain(|other| *other != active);
                return Step::Ignore;
            }
            if self.is_blocked(press, mode) || mode.exclusive {
                self.stop_sequence();
                return Step::Ignore;
            }
        }
        if now.is_copying()
            && !now.is_in_field()
            && let Some(step) = self.copy(press, keymap, now)
        {
            return step;
        }
        let found = self.find(press, None, keymap, now);
        if let Some(step) = self.take(found, press) {
            return step;
        }
        if self.pending.is_empty() {
            return Step::Pass;
        }
        // The key does not go on with the sequence.
        let gives_back = self.is_text && !press.is_escape() && !self.ignores_text(keymap);
        self.stop_sequence();
        match gives_back {
            true => Step::GiveBack,
            false => Step::Ignore,
        }
    }

    /// The keys of the list that is open. `None` when it does not have this one.
    fn in_list(&mut self, press: &Press, keymap: &Keymap, now: &impl Situation) -> Option<Step> {
        let found = self.find(press, Some(now.list_mode()?), keymap, now);
        let step = self.take(found, press);
        // Its field does not write the keys of a sequence.
        self.is_text &= step.is_none();
        step
    }

    /// The keys of copy mode. `None` when it does not have this one.
    fn copy(&mut self, press: &Press, keymap: &Keymap, now: &impl Situation) -> Option<Step> {
        let found = self.find(press, Some(COPY_MODE), keymap, now);
        let step = self.take(found, press);
        // The terminal keeps nothing: it types nothing in this mode.
        self.is_text = false;
        if step.is_some() {
            return step;
        }
        let mode = keymap.mode(COPY_MODE);
        if mode.is_some_and(|mode| self.is_blocked(press, mode) || mode.exclusive) {
            self.stop_sequence();
            return Some(Step::Ignore);
        }
        (self.pending.is_empty() && press.is_escape())
            .then(|| Step::Run(Box::new(leave_copy_mode())))
    }

    /// `None` when the shortcuts there do not have this key.
    fn take(&mut self, found: Found, press: &Press) -> Option<Step> {
        let step = match found {
            Found::Nothing => return None,
            Found::Wait(keys) => {
                let is_first = self.pending.is_empty();
                self.is_text = press.is_plain() && (is_first || self.is_text);
                self.pending = keys;
                return Some(Step::Wait);
            }
            Found::Run(binding) if binding.action == SHOW_HINTS => {
                return Some(Step::Run(Box::new(binding.clone())));
            }
            // The block knows its keys, and what they do when it has a field open.
            Found::Run(binding) if self.pending.is_empty() && binding.is_for_block() => Step::Pass,
            Found::Run(binding) => Step::Run(Box::new(binding.clone())),
            Found::Busy => Step::Ignore,
        };
        self.stop_sequence();
        Some(step)
    }

    /// Looks for the key by each of its names, from the most exact one.
    fn find<'a>(
        &self,
        press: &Press,
        mode: Option<&str>,
        keymap: &'a Keymap,
        now: &impl Situation,
    ) -> Found<'a> {
        let mut busy = false;
        for name in &press.names {
            let mut keys = self.pending.clone();
            keys.push(name.clone());
            match find(&keys, mode, keymap, now) {
                Found::Nothing => {}
                Found::Busy => busy = true,
                found => return found,
            }
        }
        match busy {
            true => Found::Busy,
            false => Found::Nothing,
        }
    }

    fn is_blocked(&self, press: &Press, mode: &Mode) -> bool {
        press.names.iter().any(|name| {
            let mut blocked = mode.blocked.iter();
            blocked.any(|keys| {
                let last = keys.split_last();
                last.is_some_and(|(last, before)| last == name && before == self.pending)
            })
        })
    }
}

/// Escape leaves a mode that has no other use for it.
fn leave_copy_mode() -> Binding {
    Binding {
        keys: vec![Key {
            mods: Mods::default(),
            name: Name::Named("esc"),
        }],
        written: None,
        action: "pane.copy_mode.exit".to_owned(),
        args: Args::default(),
        source: DEFAULT.to_owned(),
        mode: Some(COPY_MODE.to_owned()),
        block_type: None,
    }
}

/// What the highest shortcut on these keys does. When it cannot act, only the ones of the same
/// place can take over: what the user binds replaces what is under it.
fn find<'a>(
    keys: &[Key],
    mode: Option<&str>,
    keymap: &'a Keymap,
    now: &impl Situation,
) -> Found<'a> {
    let mut busy: Option<&Binding> = None;
    for binding in keymap.on(keys, mode) {
        if busy.is_some_and(|busy| busy.source != binding.source) {
            break;
        }
        if binding.keys.len() > keys.len() {
            return Found::Wait(keys.to_vec());
        }
        if now.is_available(binding) {
            return Found::Run(binding);
        }
        busy = Some(binding);
    }
    match busy {
        Some(_) => Found::Busy,
        None => Found::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::merged::binding;

    /// Actions whose name starts with `no.` cannot act, and `again.` ones repeat.
    struct Now {
        in_field: bool,
        copying: bool,
        list: Option<&'static str>,
    }

    impl Situation for Now {
        fn is_available(&self, binding: &Binding) -> bool {
            !binding.action.starts_with("no.")
        }

        fn repeats(&self, binding: &Binding) -> bool {
            binding.action.starts_with("again.")
        }

        fn is_in_field(&self) -> bool {
            self.in_field
        }

        fn is_copying(&self) -> bool {
            self.copying
        }

        fn list_mode(&self) -> Option<&str> {
            self.list
        }
    }

    struct Test {
        in_field: bool,
        copying: bool,
        list: Option<&'static str>,
        keys: Keys,
        keymap: Keymap,
    }

    /// The first ones are above the others, as in the answer of the server.
    fn with(bindings: &[(&str, &str)]) -> Test {
        let bindings = bindings.iter().map(|(keys, action)| binding(keys, action));
        let mut keymap = Keymap {
            bindings: bindings.collect(),
            modes: Vec::new(),
        };
        for binding in &keymap.bindings {
            if let Some(name) = &binding.mode
                && keymap.modes.iter().all(|mode| mode.name != *name)
            {
                keymap.modes.push(Mode {
                    name: name.clone(),
                    ..Mode::default()
                });
            }
        }
        Test {
            in_field: false,
            copying: false,
            list: None,
            keys: Keys::default(),
            keymap,
        }
    }

    fn press(key: &str, held: bool) -> Press {
        let names = vec![Key::parse(key).unwrap()];
        Press { names, held }
    }

    impl Test {
        /// What the key does: the name of the action, or of the step.
        fn press(&mut self, key: &str) -> String {
            self.send(&press(key, false))
        }

        fn hold(&mut self, key: &str) -> String {
            self.send(&press(key, true))
        }

        fn send(&mut self, press: &Press) -> String {
            let now = Now {
                in_field: self.in_field,
                copying: self.copying,
                list: self.list,
            };
            match self.keys.press(press, &self.keymap, &now) {
                Step::Run(binding) => binding.action,
                step => format!("{step:?}").to_lowercase(),
            }
        }

        fn all(&mut self, keys: &str) -> Vec<String> {
            keys.split(' ').map(|key| self.press(key)).collect()
        }
    }

    #[test]
    fn a_list_has_shortcuts_of_its_own() {
        let mut test = with(&[
            ("switcher/j", "next"),
            ("switcher/g>g", "top"),
            ("alt+t", "tab"),
        ]);
        test.in_field = true;
        assert_eq!(test.press("j"), "pass");
        test.list = Some("switcher");
        assert_eq!(
            test.all("j x g g alt+t"),
            ["next", "pass", "wait", "top", "tab"]
        );
        assert!(!test.keys.is_text());
        test.list = Some("palette");
        assert_eq!(test.press("j"), "pass");
    }

    #[test]
    fn a_key_runs_the_first_shortcut_that_can_act() {
        let mut test = with(&[("alt+w", "no.a"), ("alt+w", "b"), ("alt+w", "c")]);
        assert_eq!(test.all("alt+w w"), ["b", "pass"]);
        // The user has replaced the default one.
        test.keymap.bindings[0].source = "init.lua:3".to_owned();
        assert_eq!(test.press("alt+w"), "ignore");
    }

    #[test]
    fn a_shortcut_that_cannot_act_types_nothing() {
        let mut test = with(&[("alt+w", "no.a"), ("ctrl+b>x", "no.b")]);
        assert_eq!(
            test.all("alt+w ctrl+b x x"),
            ["ignore", "wait", "ignore", "pass"]
        );
    }

    #[test]
    fn a_block_gets_the_keys_of_its_actions() {
        let mut test = with(&[("n", "x.y"), ("ctrl+x>h", "x.z"), ("n", "a")]);
        for binding in &mut test.keymap.bindings[..2] {
            binding.block_type = Some("x".to_owned());
        }
        assert_eq!(test.press("n"), "pass");
        // It only knows single keys.
        assert_eq!(test.all("ctrl+x h"), ["wait", "x.z"]);
        let in_shell = test.keymap.for_pane(Some("shell")).unwrap();
        assert_eq!(in_shell.bindings.len(), 1);
        test.keymap = in_shell;
        assert_eq!(test.press("n"), "a");
    }

    #[test]
    fn a_sequence_waits_for_its_last_key() {
        let mut test = with(&[
            ("ctrl+b>c", "a"),
            ("ctrl+b>ctrl+b", "b"),
            ("ctrl+x>y>z", "c"),
        ]);
        assert_eq!(test.all("ctrl+b c c"), ["wait", "a", "pass"]);
        assert_eq!(test.all("ctrl+b ctrl+b"), ["wait", "b"]);
        assert_eq!(test.all("ctrl+x y z"), ["wait", "wait", "c"]);
    }

    #[test]
    fn a_sequence_can_be_left() {
        let mut test = with(&[("ctrl+b>c", "a")]);
        assert_eq!(test.all("ctrl+b esc c"), ["wait", "ignore", "pass"]);
        // As in tmux, the key after a wrong one is typed again.
        assert_eq!(test.all("ctrl+b q q"), ["wait", "ignore", "pass"]);
    }

    #[test]
    fn typed_keys_come_back_when_they_are_not_a_sequence() {
        let mut test = with(&[("j>k", "a")]);
        assert_eq!(test.all("j k"), ["wait", "a"]);
        assert_eq!(test.press("j"), "wait");
        assert!(test.keys.is_text());
        assert_eq!(test.press("a"), "giveback");
        assert_eq!(test.press("a"), "pass");
        assert_eq!(test.all("j esc"), ["wait", "ignore"]);
    }

    #[test]
    fn the_higher_of_a_key_and_a_sequence_wins() {
        let mut test = with(&[("alt+k>s", "a"), ("alt+k", "b")]);
        assert_eq!(test.all("alt+k s"), ["wait", "a"]);
        let mut test = with(&[("alt+k", "b"), ("alt+k>s", "a")]);
        assert_eq!(test.all("alt+k s"), ["b", "pass"]);
        let mut test = with(&[("alt+k>s", "no.a"), ("alt+k", "b")]);
        assert_eq!(test.press("alt+k"), "wait");
    }

    #[test]
    fn a_mode_has_its_own_keys() {
        let mut test = with(&[("resize/left", "a"), ("resize/g>g", "b"), ("left", "c")]);
        assert_eq!(test.press("left"), "c");
        test.keys.enter("resize", false);
        assert_eq!(test.all("left g g x"), ["a", "wait", "b", "pass"]);
        assert_eq!(test.all("g esc left"), ["wait", "ignore", "a"]);
        assert_eq!(test.all("esc esc left"), ["ignore", "pass", "c"]);
    }

    #[test]
    fn copy_mode_is_under_the_modes_of_the_window() {
        let bindings = [
            ("copy/h", "a"),
            ("copy/g>g", "b"),
            ("h", "c"),
            ("alt+t", "d"),
            ("resize/h", "e"),
        ];
        let mut test = with(&bindings);
        assert_eq!(test.press("h"), "c");
        test.copying = true;
        assert_eq!(test.all("h g g alt+t x"), ["a", "wait", "b", "d", "pass"]);
        assert_eq!(test.press("g"), "wait");
        assert!(!test.keys.is_text());
        assert_eq!(test.all("x esc"), ["ignore", "pane.copy_mode.exit"]);
        test.keys.enter("resize", false);
        assert_eq!(test.all("h esc h"), ["e", "ignore", "a"]);
        test.in_field = true;
        assert_eq!(test.press("h"), "pass");
    }

    #[test]
    fn an_exclusive_mode_ignores_the_other_keys() {
        let mut test = with(&[("resize/left", "a"), ("resize/g>g", "b"), ("alt+t", "c")]);
        test.keymap.modes[0].exclusive = true;
        test.keys.enter("resize", false);
        assert!(test.keys.ignores_text(&test.keymap));
        assert_eq!(test.all("x alt+t left"), ["ignore", "ignore", "a"]);
        assert_eq!(test.all("g x x"), ["wait", "ignore", "ignore"]);
        assert_eq!(test.all("esc alt+t"), ["ignore", "c"]);
    }

    #[test]
    fn a_mode_can_block_keys_and_bind_escape() {
        let mut test = with(&[("resize/left", "a"), ("resize/esc", "b"), ("right", "c")]);
        test.keymap.modes[0].blocked = vec![Key::parse_all("right").unwrap()];
        test.keys.enter("resize", false);
        assert_eq!(test.all("right esc left"), ["ignore", "b", "a"]);
        test.keys.exit();
        assert_eq!(test.press("right"), "c");
    }

    #[test]
    fn modes_are_inside_each_other() {
        let mut test = with(&[("a/x", "in a"), ("a/y", "in a"), ("b/x", "in b")]);
        test.keys.enter("a", false);
        test.keys.enter("b", false);
        assert_eq!(test.all("x y"), ["in b", "in a"]);
        assert_eq!(test.keys.mode(), Some("b"));
        assert_eq!(
            test.all("esc x esc x"),
            ["ignore", "in a", "ignore", "pass"]
        );
    }

    #[test]
    fn a_mode_for_once_ends_with_its_first_shortcut() {
        let mut test = with(&[("m/x", "a"), ("alt+t", "b")]);
        test.keys.enter("m", true);
        assert_eq!(test.all("z alt+t x x"), ["pass", "b", "a", "pass"]);
    }

    #[test]
    fn a_held_key_does_not_change_its_mind() {
        let mut test = with(&[("alt+t", "a"), ("alt+l", "again.b"), ("ctrl+b>x", "c")]);
        assert_eq!(
            (test.press("alt+t"), test.hold("alt+t")),
            ("a".into(), "ignore".into())
        );
        assert_eq!(test.press("alt+l"), "again.b");
        assert_eq!(test.hold("alt+l"), "again.b");
        assert_eq!(test.all("ctrl+b x"), ["wait", "c"]);
        // Its shortcut has run: it types nothing.
        assert_eq!(test.hold("x"), "ignore");
        assert_eq!(
            (test.press("x"), test.hold("x")),
            ("pass".into(), "pass".into())
        );
        assert_eq!(
            (test.press("ctrl+b"), test.hold("ctrl+b")),
            ("wait".into(), "ignore".into())
        );
        assert_eq!(test.press("x"), "c");
    }

    #[test]
    fn a_field_gets_what_the_user_types() {
        let mut test = with(&[("m/x", "a"), ("j", "b"), ("alt+t", "c"), ("ctrl+b>x", "d")]);
        test.keys.enter("m", false);
        test.in_field = true;
        assert_eq!(test.all("x j esc alt+t"), ["pass", "pass", "pass", "c"]);
        assert_eq!(test.all("ctrl+b x x"), ["wait", "d", "pass"]);
        // A key held since before the field was there.
        assert_eq!(
            (test.press("alt+t"), test.hold("alt+t")),
            ("c".into(), "ignore".into())
        );
        assert_eq!(
            (test.press("x"), test.hold("x")),
            ("pass".into(), "pass".into())
        );
    }

    #[test]
    fn the_most_exact_name_of_a_key_comes_first() {
        let mut test = with(&[("alt+/", "a"), ("alt+shift+7", "b")]);
        let names = ["alt+shift+7", "alt+/"].map(|key| Key::parse(key).unwrap());
        let press = Press {
            names: names.to_vec(),
            held: false,
        };
        assert_eq!(test.send(&press), "b");
    }

    #[test]
    fn modes_that_are_gone_are_left() {
        let mut test = with(&[("m/x", "a")]);
        test.keys.enter("m", false);
        test.keys.follow(&Keymap::default());
        assert_eq!(test.keys.mode(), None);
    }
}
