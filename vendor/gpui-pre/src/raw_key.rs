//! HERDR (dinorex): What the keyboard reported, for terminals. A `Keystroke` has the character of
//! the key but not its place, and drops shift from symbols.

use crate::Modifiers;
use std::cell::Cell;

/// The key behind the event that is dispatched now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawKey {
    /// Its evdev code: the same place on every keyboard, whatever the layout.
    pub code: u32,
    /// False when it goes up.
    pub pressed: bool,
    /// The character it types without modifiers.
    pub unshifted: Option<char>,
    /// The modifiers the layout used to make the text.
    pub consumed: Modifiers,
    /// Whether Num Lock is on.
    pub num_lock: bool,
}

thread_local!(static CURRENT: Cell<Option<RawKey>> = const { Cell::new(None) });

/// The key that made the current key or modifier event. `None` outside of one, or when the event
/// does not come from a keyboard.
pub fn raw_key() -> Option<RawKey> {
    CURRENT.get()
}

/// For platforms: call it around the dispatch of a key.
pub fn set_raw_key(key: Option<RawKey>) {
    CURRENT.set(key);
}
