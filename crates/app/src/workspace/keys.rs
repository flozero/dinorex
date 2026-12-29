//! The keys of the window: each one goes to a shortcut, or on to what has the focus.
//!
//! The window sees a key first. Only a `KeyBinding` of GPUI inside what has the focus comes
//! before, such as the ones of a text field.

use super::{Named, Popup, Workspace};
use crate::actions::{self, Call, NotDone};
use crate::keymap::{self, Binding, Keymap, Keys, Press, Situation, Step};
use crate::remote;
use crate::settings;
use dinorex_term_view::{FindShortcuts, TerminalView};
use gpui::{App, Context, Entity, KeyDownEvent, Window};
use gpui_base::input;
use rex_client::{BlockId, KeyAction, Origin, SessionId};
use std::sync::Arc;

/// What the shortcuts need to know of the window.
struct Now<'a> {
    workspace: &'a Workspace,
    in_field: bool,
    cx: &'a App,
}

impl Situation for Now<'_> {
    fn is_available(&self, binding: &Binding) -> bool {
        remote::is_function(binding)
            || self.workspace.settings().is_some() && settings::takes(&binding.action)
            || self.in_field && edit_in_field(&binding.action).is_some()
            || actions::why_not(&binding.call(), self.workspace, self.cx).is_none()
    }

    fn repeats(&self, binding: &Binding) -> bool {
        // A function may give the key to the program, that wants to hear of it again.
        remote::is_function(binding) || actions::repeats(&binding.action, self.cx)
    }

    fn is_in_field(&self) -> bool {
        self.in_field
    }

    fn is_copying(&self) -> bool {
        self.workspace.is_copying(self.cx)
    }

    fn list_mode(&self) -> Option<&str> {
        self.workspace.list_mode()
    }
}

impl Workspace {
    /// The state of the shortcuts: the mode and the sequence.
    pub fn keys(&self) -> &Keys {
        &self.keys
    }

    pub fn change_keys(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Keys)) {
        change(&mut self.keys);
        self.tell_mode(cx);
        self.follow_hints(true, cx);
    }

    /// The shortcuts that the current pane can have. A block does not hear the keys of a field.
    pub fn keymap_here(&self, in_field: bool, cx: &App) -> Arc<Keymap> {
        let keymap = keymap::get(cx).keymap();
        let block = self.current_block(cx).filter(|_| !in_field);
        match keymap.for_pane(block.as_ref().map(|block| block.creator.as_str())) {
            Some(here) => Arc::new(here),
            None => keymap.clone(),
        }
    }

    /// The terminal of the current pane.
    pub fn terminal(&self, cx: &App) -> Option<Entity<TerminalView>> {
        let (session, block) = self.current_pane(cx)?;
        self.terminal_of(&session, &block, cx)
    }

    /// The terminal of a block, if its pane was on screen once.
    pub fn terminal_of(
        &self,
        session: &SessionId,
        block: &BlockId,
        cx: &App,
    ) -> Option<Entity<TerminalView>> {
        let rex = self.core.read(cx).rex();
        let pane = Named::Pane(session.clone(), block.clone()).known(rex);
        self.terminals().into_iter().find(|terminal| {
            let terminal = terminal.read(cx);
            let session = terminal.session().clone();
            Named::Pane(session, terminal.block().clone()).known(rex) == pane
        })
    }

    pub fn is_copying(&self, cx: &App) -> bool {
        let terminal = self.terminal(cx);
        terminal.is_some_and(|terminal| terminal.read(cx).is_copying())
    }

    /// Whether the find bar of the current pane is open.
    pub fn is_finding(&self, cx: &App) -> bool {
        let terminal = self.terminal(cx);
        terminal.is_some_and(|terminal| terminal.read(cx).is_finding())
    }

    pub(super) fn terminals(&self) -> Vec<Entity<TerminalView>> {
        let terminals = self.terminals.iter();
        terminals
            .filter_map(|terminal| terminal.upgrade())
            .collect()
    }

    /// A pane has opened its terminal.
    pub fn add_terminal(&mut self, terminal: &Entity<TerminalView>, cx: &mut Context<Self>) {
        self.terminals.retain(|other| other.upgrade().is_some());
        self.terminals.push(terminal.downgrade());
        let ignores = self.ignores_text;
        terminal.update(cx, |terminal, _| {
            terminal.ignore_text(ignores);
            terminal.leave_copy_keys();
        });
    }

    /// In some modes, an input method must not write in the terminals.
    fn tell_mode(&mut self, cx: &mut Context<Self>) {
        let ignores = self.keys.ignores_text(keymap::get(cx).keymap());
        if ignores == self.ignores_text {
            return;
        }
        self.ignores_text = ignores;
        for terminal in self.terminals() {
            terminal.update(cx, |terminal, _| terminal.ignore_text(ignores));
        }
    }

    /// The shortcuts have changed.
    pub(super) fn follow_shortcuts(&mut self, cx: &mut Context<Self>) {
        let keymap = keymap::get(cx).keymap().clone();
        self.send_kept(true, cx);
        self.change_keys(cx, |keys| keys.follow(&keymap));
        let find = FindShortcuts {
            next: actions::shortcut("client.find.next", cx),
            previous: actions::shortcut("client.find.previous", cx),
        };
        cx.set_global(find);
        let shortcut = actions::shortcut("client.notice.dismiss", cx);
        let has_errors = keymap::get(cx).has_errors();
        self.notices.update(cx, |notices, cx| {
            notices.set_shortcut(shortcut, cx);
            if !has_errors {
                notices.dismiss_topic(keymap::TOPIC, cx);
            }
        });
    }

    /// The user goes on with something else than the sequence.
    pub fn stop_sequence(&mut self, cx: &mut Context<Self>) {
        self.send_kept(true, cx);
        self.keys.stop_sequence();
        self.follow_hints(false, cx);
    }

    /// The terminals keep the keys of a sequence that may be text. Now they send it or forget it.
    fn send_kept(&self, sent: bool, cx: &mut Context<Self>) {
        if self.keys.is_text() {
            for terminal in self.terminals() {
                terminal.update(cx, |terminal, _| terminal.release_keys(sent));
            }
        }
    }

    /// Returns whether a shortcut took the key.
    pub(super) fn press_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.press(&Press::new(event, window), Some(event), window, cx)
    }

    /// A character of an input method while the terminal is in copy mode.
    pub fn copy_mode_character(
        &mut self,
        character: char,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.press(&Press::written(character), None, window, cx);
    }

    /// Returns whether the key goes no further. `event` is what the keyboard said.
    fn press(
        &mut self,
        press: &Press,
        event: Option<&KeyDownEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.record(press, window, cx) {
            return true;
        }
        let in_field = self.is_in_field(window, cx);
        let keymap = self.keymap_here(in_field, cx);
        let step = match self.step(press, &keymap, in_field, cx) {
            Step::GiveBack => self.step(press, &keymap, in_field, cx),
            step => step,
        };
        match step {
            // A second one cannot come: no sequence is left.
            Step::Pass | Step::GiveBack => return false,
            Step::Wait if self.keys.is_text() => {
                // The terminal gets the key, but does not send it yet.
                if let Some(terminal) = self.terminal(cx) {
                    terminal.update(cx, |terminal, _| terminal.keep_keys());
                }
                return false;
            }
            Step::Wait | Step::Ignore => {}
            Step::Run(binding) => self.run_shortcut(&binding, press, event, window, cx),
        }
        true
    }

    /// Asks what the key does, and tells the terminals what becomes of the keys before it.
    fn step(
        &mut self,
        press: &Press,
        keymap: &Arc<Keymap>,
        in_field: bool,
        cx: &mut Context<Self>,
    ) -> Step {
        let mut keys = self.keys.clone();
        let now = Now {
            workspace: self,
            in_field,
            cx,
        };
        let step = keys.press(press, keymap, &now);
        if !keys.is_text() {
            self.send_kept(step == Step::GiveBack, cx);
        }
        let mode_changed = keys.mode() != self.keys.mode();
        self.keys = keys;
        if mode_changed {
            self.tell_mode(cx);
        }
        self.follow_hints(mode_changed, cx);
        step
    }

    /// Whether the keys go to a field, a menu or a question, not to a program.
    fn is_in_field(&self, window: &Window, cx: &App) -> bool {
        let focused = window.focused(cx);
        let is_ours = |focus| focus == self.focus || Some(&focus) == self.keyboard.as_ref();
        let terminal = self.terminal(cx);
        let takes_keys = terminal.is_some_and(|terminal| {
            let terminal = terminal.read(cx);
            terminal.is_asking() || terminal.waits_for_character()
        });
        takes_keys || !focused.is_none_or(is_ours)
    }

    fn run_shortcut(
        &mut self,
        binding: &Binding,
        press: &Press,
        event: Option<&KeyDownEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.new_typed_session(&binding.action, window, cx) || !self.popup_lets(&binding.action)
        {
            return;
        }
        if self.use_in_settings(&binding.action, window, cx) {
            return;
        }
        if self.is_in_field(window, cx)
            && let Some(edit) = edit_in_field(&binding.action)
        {
            return window.dispatch_action(edit, cx);
        }
        if !remote::is_function(binding) {
            // What it needs was there a moment ago.
            let _ = actions::perform_from(Origin::Key, self, &binding.call(), window, cx);
            return;
        }
        let action = match press.held {
            true => KeyAction::Repeat,
            false => KeyAction::Press,
        };
        let last = binding.server_keys().last();
        // The key as the keyboard gave it, when the server can recognize it.
        let is_exact = binding.written.is_none() && last == press.names.first();
        let key = event.filter(|_| is_exact);
        let key = key.and_then(|event| dinorex_term_view::server_key(event, window));
        let key = key.or_else(|| Some(last?.for_server(action)));
        if let Some(key) = key {
            remote::send_key(self, binding, &key, cx);
        }
    }

    /// Runs what a button or a menu asks, unless a popup is in the way.
    pub fn run_call(&mut self, call: &Call, window: &mut Window, cx: &mut Context<Self>) {
        if self.popup_lets(&call.name)
            && let Err(NotDone::Wrong(why)) = actions::perform(self, call, window, cx)
        {
            eprintln!("dinorex: {}: {why}", call.name);
        }
    }

    /// A menu waits for a choice. The settings are over the panes. In the palette, only the
    /// shortcuts of lists, of text and of other pages work.
    fn popup_lets(&self, action: &str) -> bool {
        let is_activity = self.activity_popup().is_some();
        if is_activity && matches!(action, "client.tab.next" | "client.tab.previous") {
            return true;
        }
        if is_activity || self.picker().is_some() {
            return action.starts_with("client.sidebar.")
                || action == "client.palette.toggle"
                || action.starts_with("client.list.")
                || action == "client.key_hints.show"
                || actions::opens_page(action)
                || edit_in_field(action).is_some();
        }
        if self.settings().is_some() {
            return settings::lets(action)
                || settings::takes(action)
                || edit_in_field(action).is_some();
        }
        let popup = self.popup().filter(|open| !open.closing);
        !popup.is_some_and(|open| matches!(open.popup, Popup::Menu(_)))
    }
}

/// The shortcuts that edit text do it in the field that has the focus.
fn edit_in_field(action: &str) -> Option<Box<dyn gpui::Action>> {
    Some(match action {
        "pane.copy" => Box::new(input::Copy),
        "pane.paste" => Box::new(input::Paste),
        "dinorex.cut" => Box::new(input::Cut),
        "pane.select_all" => Box::new(input::SelectAll),
        _ => return None,
    })
}
