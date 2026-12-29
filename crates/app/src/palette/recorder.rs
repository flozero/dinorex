//! Waits for the keys of a new shortcut. It has the keyboard: no shortcut runs meanwhile, and
//! nothing is typed.

use crate::actions::{self, Call};
use crate::keymap::{self, Binding, Key, Press, readable_keys};
use crate::workspace::Workspace;
use dinorex_ui::picker::Kind;
use dinorex_ui::{Elevation, TextRole, Theme, Typography, fading_text, keycap, popup};
use gpui::{
    App, Context, Div, FocusHandle, Focusable, Pixels, SharedString, Window, div, prelude::*, px,
};

pub struct Recorder {
    call: Call,
    /// The shortcut that the new one replaces.
    old: Option<Binding>,
    keys: Vec<Key>,
    focus: FocusHandle,
    /// Why the last key was not taken.
    problem: Option<SharedString>,
    /// The user was told that the keys do something else.
    warned: bool,
}

#[derive(Debug, PartialEq)]
pub enum Heard {
    Nothing,
    Cancel,
    Save,
}

impl Recorder {
    pub fn new(call: Call, old: Option<Binding>, cx: &mut App) -> Self {
        Self {
            call,
            old,
            keys: Vec::new(),
            focus: cx.focus_handle(),
            problem: None,
            warned: false,
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.focus.focus(window, cx);
    }

    pub fn has_focus(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    fn mode(&self) -> Option<&str> {
        self.old.as_ref()?.mode.as_deref()
    }

    /// What uses these keys already.
    pub fn others(&self, cx: &App) -> Vec<Binding> {
        if self.keys.is_empty() {
            return Vec::new();
        }
        let keymap = keymap::get(cx).keymap().clone();
        let bindings = keymap.bindings.iter();
        let others = bindings.filter(|binding| {
            let is_same =
                binding.keys.starts_with(&self.keys) || self.keys.starts_with(&binding.keys);
            is_same && binding.mode.as_deref() == self.mode() && binding.call() != self.call
        });
        others.cloned().collect()
    }

    /// `is_used`: the keys recorded until now do something else.
    pub fn press(&mut self, press: &Press, is_used: bool) -> Heard {
        if press.held {
            return Heard::Nothing;
        }
        self.problem = None;
        let Some(key) = press.names.iter().find(|key| key.is_known()) else {
            self.problem = Some("Shortcuts cannot use this key.".into());
            return Heard::Nothing;
        };
        match key.plain_name() {
            Some("esc") => return Heard::Cancel,
            Some("left") if self.keys.is_empty() => return Heard::Cancel,
            Some("backspace" | "delete") => {
                self.keys.clear();
                self.warned = false;
                return Heard::Nothing;
            }
            Some("enter") if !self.keys.is_empty() => {
                if self.warned || !is_used {
                    return Heard::Save;
                }
                self.warned = true;
                return Heard::Nothing;
            }
            Some("enter" | "tab") => {
                self.problem = Some("Hold Ctrl, Alt or Super with this key.".into());
                return Heard::Nothing;
            }
            _ => {}
        }
        // The keys after the first one of a sequence type nothing. In a mode, none does.
        let is_first = self.keys.is_empty() && self.mode().is_none();
        if is_first && !press.can_leave_a_field() {
            self.problem = Some("Hold Ctrl, Alt or Super with this key.".into());
            return Heard::Nothing;
        }
        self.warned = false;
        self.keys.push(key.clone());
        Heard::Nothing
    }

    pub fn save(&self, cx: &mut App) -> Result<(), String> {
        let shortcuts = keymap::shared(cx).clone();
        shortcuts.update(cx, |shortcuts, cx| {
            if let Some(old) = &self.old {
                shortcuts.remove(old, cx)?;
            }
            shortcuts.set(&self.keys, &self.call, self.mode(), cx)
        })
    }

    pub fn card(&self, width: Pixels, window: &Window, cx: &App) -> Div {
        let sizes = Kind::Palette.sizes();
        let surfaces = &Theme::get(cx).surfaces;
        let others = self.others(cx);
        let note = match (&self.problem, others.first()) {
            (Some(problem), _) => problem.clone(),
            (None, Some(other)) => {
                let title = actions::title(&other.call(), cx);
                let end = if self.warned {
                    " Press Enter again to use them here."
                } else {
                    ""
                };
                format!("These keys are for {title}.{end}").into()
            }
            (None, None) if self.keys.is_empty() => {
                "Press the new keys. Several in a row make a sequence.".into()
            }
            (None, None) => "Press Enter to keep them, or go on with a sequence.".into(),
        };
        let keys = match self.keys.is_empty() {
            true => div()
                .text_color(surfaces.placeholder)
                .child("Waiting for keys…"),
            false => div().flex().gap(px(6.)).children(
                self.keys
                    .iter()
                    .map(|key| keycap(readable_keys(std::slice::from_ref(key)), cx)),
            ),
        };
        let hint = |label: &'static str, key: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(label)
                .child(keycap(key, cx))
        };
        popup(Elevation::Palette, window, cx)
            .occlude()
            .track_focus(&self.focus)
            .absolute()
            .top(sizes.top.unwrap_or_default())
            .w(width)
            .rounded(sizes.radius)
            .text_role(TextRole::Row)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .p(sizes.inset + sizes.row_padding)
                    .child(fading_text(actions::title(&self.call, cx)))
                    .child(div().flex().items_center().h(sizes.field).child(keys))
                    .child(
                        div()
                            .text_role(TextRole::Caption)
                            .text_color(surfaces.text_secondary)
                            .child(note),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(14.))
                    .h(sizes.footer)
                    .px(sizes.inset + sizes.row_padding)
                    .border_t_1()
                    .border_color(surfaces.popup_divider)
                    .text_role(TextRole::Caption)
                    .text_color(surfaces.text_secondary)
                    .child(hint("Cancel", "Esc"))
                    .child(hint("Clear", "Backspace"))
                    .child(hint("Save", "Enter")),
            )
    }
}

impl Workspace {
    /// Gives a key to the recorder, of the palette or of the settings. Returns false when nothing
    /// is recorded.
    pub(crate) fn record(
        &mut self,
        press: &Press,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(screen) = self.settings().cloned()
            && screen.update(cx, |screen, cx| screen.hear(press, window, cx))
        {
            return true;
        }
        let Some(palette) = &mut self.palette else {
            return false;
        };
        let Some(mut recorder) = palette.recorder.take() else {
            return false;
        };
        // The user has gone to something else.
        if !recorder.has_focus(window) {
            self.close_palette(window, cx);
            return false;
        }
        let is_used = !recorder.others(cx).is_empty();
        match recorder.press(press, is_used) {
            Heard::Nothing => palette.recorder = Some(recorder),
            Heard::Cancel => self.stop_recording(window, cx),
            Heard::Save => {
                let saved = recorder.save(cx);
                self.stop_recording(window, cx);
                if let (Err(why), Some((picker, _))) = (saved, self.picker()) {
                    picker
                        .clone()
                        .update(cx, |picker, cx| picker.refuse(why, cx));
                }
            }
        }
        cx.notify();
        true
    }

    /// The page of the shortcuts has the keyboard again.
    pub(crate) fn stop_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(palette) = &mut self.palette {
            palette.recorder = None;
            palette.picker.focus_handle(cx).focus(window, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::{Mods, Name};
    use dinorex_term_view::place_name;
    use gpui::TestAppContext;

    #[gpui::test]
    fn a_key_that_the_file_cannot_have_is_refused(cx: &mut TestAppContext) {
        let mut taken = 0;
        for code in 1..=255 {
            let mods = Mods {
                ctrl: true,
                ..Mods::default()
            };
            let name = Name::Place(place_name(code).to_owned());
            let press = Press {
                names: vec![Key { mods, name }],
                held: false,
            };
            let call = Call::from("pane.zoom");
            let mut recorder = cx.update(|cx| Recorder::new(call, None, cx));
            assert_eq!(recorder.press(&press, false), Heard::Nothing);
            assert_ne!(recorder.keys.is_empty(), recorder.problem.is_none());
            assert!(recorder.keys.iter().all(Key::is_known), "{code}");
            taken += recorder.keys.len();
        }
        assert!(taken > 100, "{taken}");
    }
}
