//! What the next key can do: after the first keys of a sequence, while a mode is on, and on the
//! tabs while the modifiers of their shortcuts are held.

mod rows;
mod view;

pub use view::layer;

use crate::actions::{self, Call};
use crate::keymap::{self, Binding, COPY_MODE, Mods, readable_keys};
use crate::remote;
use crate::workspace::Workspace;
use dinorex_ui::Settings;
use gpui::{App, Context, ModifiersChangedEvent, SharedString, Task};
use rex_client::WindowId;
use std::collections::HashMap;
use std::time::Duration;

/// A mode with no more keys than this lists them without a click.
const FEW_KEYS: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Shown {
    #[default]
    Nothing,
    Small,
    Full,
}

#[derive(Default)]
pub struct Hints {
    sequence: Shown,
    /// The sequence has just started.
    sequence_wait: Option<Task<()>>,
    /// Whether the hint of the mode shows every key.
    mode_is_full: bool,
    /// Held long enough to show the shortcuts of the tabs.
    tab_mods: Option<Mods>,
    tab_wait: Option<Task<()>>,
}

/// What to draw.
#[derive(Clone)]
pub struct Hint {
    /// The keys pressed until now, or the name of the mode.
    chip: SharedString,
    is_mode: bool,
    is_full: bool,
    /// Whether Escape ends the sequence or the mode.
    escapes: bool,
    rows: Vec<Row>,
    /// Few enough keys to list them without a click.
    is_short: bool,
}

/// The chip, whether every key shows, and the rows.
#[cfg(test)]
pub type Told = (String, bool, Vec<(String, String)>);

#[cfg(test)]
impl Hint {
    pub fn told(&self) -> Option<Told> {
        let rows = self.rows.iter();
        let rows = rows.map(|row| (row.title.to_string(), row.keys.to_string()));
        Some((self.chip.to_string(), self.is_full, rows.collect()))
    }
}

#[derive(Clone)]
struct Row {
    title: SharedString,
    keys: SharedString,
    /// It cannot run now.
    is_dim: bool,
}

impl Workspace {
    pub fn has_hints(&self) -> bool {
        !self.keys().pending().is_empty() || self.keys().mode().is_some()
    }

    /// Shows every key at once.
    pub fn show_hints(&mut self, cx: &mut Context<Self>) {
        match self.keys().pending().is_empty() {
            true => self.hints.mode_is_full = true,
            false => self.hints.sequence = Shown::Full,
        }
        cx.notify();
    }

    /// Call it when the sequence or the mode has changed.
    pub fn follow_hints(&mut self, mode_changed: bool, cx: &mut Context<Self>) {
        let waits = !self.keys().pending().is_empty();
        if mode_changed {
            self.hints.mode_is_full = false;
            cx.notify();
        }
        if !waits {
            self.hints.sequence_wait = None;
            if self.hints.sequence != Shown::Nothing {
                self.hints.sequence = Shown::Nothing;
                cx.notify();
            }
            return;
        }
        if self.hints.sequence != Shown::Nothing {
            return cx.notify();
        }
        let settings = Settings::get(cx);
        if settings.sequence_hints && self.hints.sequence_wait.is_none() {
            let show = |this: &mut Self| this.hints.sequence = Shown::Small;
            self.hints.sequence_wait = Some(after(settings.sequence_hint_delay, show, cx));
        }
    }

    /// A click on a hint shows every key, or only the first ones again.
    fn toggle_hint(&mut self, cx: &mut Context<Self>) {
        match self.hints.sequence {
            Shown::Nothing => self.hints.mode_is_full = !self.hints.mode_is_full,
            Shown::Small => self.hints.sequence = Shown::Full,
            Shown::Full => self.hints.sequence = Shown::Small,
        }
        cx.notify();
    }

    pub fn hint(&self, cx: &App) -> Option<Hint> {
        let keymap = &self.keymap_here(false, cx);
        let keys = self.keys();
        let pressed = keys.pending();
        if self.hints.sequence != Shown::Nothing {
            let mut places = keys.places(keymap);
            if self.is_copying(cx) && places.last() == Some(&None) {
                places.insert(places.len() - 1, Some(COPY_MODE));
            }
            if let Some(mode) = self.list_mode() {
                places.insert(0, Some(mode));
            }
            let next = rows::next(keymap, &places, pressed);
            return Some(Hint {
                chip: readable_keys(pressed).into(),
                is_mode: false,
                is_full: self.hints.sequence == Shown::Full,
                escapes: !next.iter().any(|next| is_escape(next, pressed.len())),
                rows: self.hint_rows(&next, pressed.len(), cx),
                is_short: false,
            });
        }
        let mode = keys.mode().filter(|_| Settings::get(cx).mode_hint)?;
        let next = rows::next(keymap, &[Some(mode)], &[]);
        Some(Hint {
            chip: mode.to_owned().into(),
            is_mode: true,
            is_full: self.hints.mode_is_full,
            escapes: !next.iter().any(|next| is_escape(next, 0)),
            rows: self.hint_rows(&next, 0, cx),
            is_short: next.len() <= FEW_KEYS,
        })
    }

    fn hint_rows(&self, next: &[&Binding], pressed: usize, cx: &App) -> Vec<Row> {
        let row = |row: rows::Row| {
            let title = match remote::is_function(row.first) {
                true => format!("Function of {}", row.first.source).into(),
                false => actions::title(&row.call, cx),
            };
            Row {
                title,
                keys: row.keys.into(),
                is_dim: !remote::is_function(row.first)
                    && actions::why_not(&row.first.call(), self, cx).is_some(),
            }
        };
        rows::rows(next, pressed).into_iter().map(row).collect()
    }

    /// The modifiers of the keyboard have changed.
    pub fn hold_modifiers(&mut self, event: &ModifiersChangedEvent, cx: &mut Context<Self>) {
        self.forget_tab_keys(cx);
        let mods = Mods {
            ctrl: event.modifiers.control,
            alt: event.modifiers.alt,
            shift: event.modifiers.shift,
            cmd: event.modifiers.platform,
        };
        let settings = Settings::get(cx);
        if settings.tab_shortcut_hints && tab_key(1, mods, cx).is_some() {
            let show = move |this: &mut Self| this.hints.tab_mods = Some(mods);
            self.hints.tab_wait = Some(after(settings.tab_shortcut_delay, show, cx));
        }
    }

    pub fn forget_tab_keys(&mut self, cx: &mut Context<Self>) {
        self.hints.tab_wait = None;
        if self.hints.tab_mods.take().is_some() {
            cx.notify();
        }
    }

    /// The key that goes to each tab, while the modifiers before it are held.
    pub fn tab_keys(&self, cx: &App) -> HashMap<WindowId, SharedString> {
        let Some(mods) = self.hints.tab_mods else {
            return HashMap::new();
        };
        let tabs = self.tabs_on_screen(cx).into_iter().zip(1..);
        let keys = tabs.filter_map(|((_, tab), index)| Some((tab, tab_key(index, mods, cx)?)));
        keys.collect()
    }
}

/// The key that goes to this tab, when these are its modifiers.
fn tab_key(index: i64, mods: Mods, cx: &App) -> Option<SharedString> {
    let call = Call::from("client.tab.goto").with("index", index);
    let mut keys = keymap::get(cx).keymap().keys_of(&call);
    keys.find_map(|keys| match keys {
        [key] if key.mods == mods && mods != Mods::default() => Some(key.name.readable().into()),
        _ => None,
    })
}

fn is_escape(binding: &Binding, pressed: usize) -> bool {
    binding.keys[pressed].is_plain_escape()
}

fn after(
    delay: Duration,
    show: impl FnOnce(&mut Workspace) + 'static,
    cx: &Context<Workspace>,
) -> Task<()> {
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(delay).await;
        let _ = this.update(cx, |this, cx| {
            show(this);
            cx.notify();
        });
    })
}
