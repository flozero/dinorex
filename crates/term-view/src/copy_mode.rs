//! Copy mode: its keys, its badge, and what it asks the terminal, which keeps the cursor.

use std::time::Instant;

use dinorex_term::{CharacterSearch, Motion, Selecting, Toward};
use dinorex_ui::{Settings, TextRole, Theme, Typography};
use gpui::{
    AnyElement, ClipboardItem, Context, IntoElement, Keystroke, Task, Window, div, prelude::*, px,
};

use crate::copy_keys::{self, CopyModeAction, Pending};
use crate::drawing::FLASH;
use crate::view::{TerminalEvent, TerminalView};

#[derive(Default)]
pub struct CopyMode {
    pending: Pending,
    last_character: Option<CharacterSearch>,
}

/// What the app calls.
impl TerminalView {
    /// The terminal stands still, and the keys move a cursor in it. See [`COPY_MODE_KEYS`].
    ///
    /// [`COPY_MODE_KEYS`]: crate::COPY_MODE_KEYS
    pub fn enter_copy_mode(&mut self, cx: &mut Context<Self>) {
        if self.is_copying() || self.frame.lines.is_empty() {
            return;
        }
        self.show_live();
        self.glide.stop();
        self.preedit.clear();
        self.copying = Some(CopyMode::default());
        self.terminal.enter_copy_mode();
        cx.notify();
    }

    /// Back to the program, where the view was.
    pub fn leave_copy_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_copying() {
            self.end_copy_mode(window, cx);
            self.terminal.leave_copy_mode();
        }
    }

    pub fn is_copying(&self) -> bool {
        self.copying.is_some()
    }

    /// The next key is the character to go to, not a shortcut.
    pub fn waits_for_character(&self) -> bool {
        let copying = self.copying.as_ref();
        copying.is_some_and(|copying| copying.pending.search.is_some())
    }

    /// The app has the keys of copy mode among its shortcuts, and calls
    /// [`Self::copy_mode_action`]. The view leaves them alone.
    pub fn leave_copy_keys(&mut self) {
        self.copy_keys_are_outside = true;
    }

    /// How many times to do the next motion. The digits typed before no longer count.
    pub fn set_copy_mode_count(&mut self, count: u32) {
        if let Some(copying) = &mut self.copying {
            copying.pending.count = Some(count);
        }
    }

    /// Does what a key of copy mode does. Outside of the mode it does nothing.
    pub fn copy_mode_action(
        &mut self,
        action: CopyModeAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(copying) = &mut self.copying else {
            return;
        };
        self.glide.stop();
        if let CopyModeAction::Digit(digit) = action
            && (digit > 0 || copying.pending.count.is_some())
        {
            return copying.pending.add_digit(digit);
        }
        let count = copying.pending.count.take();
        copying.pending.search = None;
        match action {
            CopyModeAction::Move(motion) => self.terminal.copy_go(motion, count, false),
            CopyModeAction::SelectTo(motion) => self.terminal.copy_go(motion, count, true),
            CopyModeAction::Digit(_) => self.terminal.copy_go(Motion::LineStart, None, false),
            CopyModeAction::Select(selecting) => self.terminal.copy_select(selecting),
            CopyModeAction::SwapEnds => self.terminal.copy_swap_ends(),
            CopyModeAction::Yank => self.yank(window, cx),
            CopyModeAction::CopyToLineEnd => {
                self.terminal.copy_select_line_end();
                self.yank(window, cx);
            }
            CopyModeAction::Search(toward) => self.open_find_bar(toward, window, cx),
            CopyModeAction::SearchAgain => self.search_on(self.find_direction(), window, cx),
            CopyModeAction::SearchOpposite => {
                self.search_on(self.find_direction().opposite(), window, cx);
            }
            CopyModeAction::FindCharacter { forward, till } => {
                copying.pending.count = count;
                copying.pending.search = Some(CharacterSearch {
                    character: ' ',
                    forward,
                    till,
                    again: false,
                });
            }
            CopyModeAction::FindCharacterAgain | CopyModeAction::FindCharacterOpposite => {
                let Some(mut search) = copying.last_character else {
                    return;
                };
                search.again = true;
                search.forward ^= action == CopyModeAction::FindCharacterOpposite;
                self.terminal
                    .copy_go(Motion::Character(search), count, false);
            }
            CopyModeAction::Leave => self.leave_copy_mode(window, cx),
        }
    }
}

impl TerminalView {
    /// A key while the mode is on. None of them goes to the program.
    pub(crate) fn copy_mode_key(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(copying) = &mut self.copying else {
            return;
        };
        if let Some(search) = copying.pending.search.take() {
            let count = copying.pending.count.take();
            if let Some(character) = copy_keys::typed(keystroke) {
                let search = CharacterSearch {
                    character,
                    ..search
                };
                copying.last_character = Some(search);
                self.terminal
                    .copy_go(Motion::Character(search), count, false);
            }
            // Any other key gives the search up.
            return;
        }
        if self.copy_keys_are_outside {
            // No shortcut has this key.
            copying.pending = Pending::default();
            return;
        }
        match copy_keys::action(&copy_keys::name(keystroke)) {
            Some(action) => self.copy_mode_action(action, window, cx),
            None => copying.pending = Pending::default(),
        }
    }

    /// A character that an input method wrote, or that takes two keys on this layout.
    pub(crate) fn copy_mode_character(
        &mut self,
        character: char,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.copy_keys_are_outside && !self.waits_for_character() {
            return cx.emit(TerminalEvent::CopyModeCharacter(character));
        }
        let keystroke = Keystroke {
            key_char: Some(character.to_string()),
            ..Default::default()
        };
        self.copy_mode_key(&keystroke, window, cx);
    }

    fn search_on(&mut self, toward: Toward, window: &mut Window, cx: &mut Context<Self>) {
        self.show_last_search(window, cx);
        self.terminal.go_to_match(toward);
    }

    /// Copies what is selected, and gives the keyboard back at once. The copy stays on screen for
    /// as long as the flash is bright.
    pub(crate) fn yank(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.terminal.selected_text();
        self.end_copy_mode(window, cx);
        self.leaving_copy_mode = Some(Task::ready(()));
        // On its own: the next key ends the flash, not the copy.
        cx.spawn(async move |view, cx| {
            let text = text.await;
            let is_copied = text.is_some();
            if let Some(text) = text {
                cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text)));
            }
            let _ = view.update(cx, |view, cx| match is_copied {
                true => view.start_flash(cx),
                false => view.show_live(),
            });
        })
        .detach();
    }

    /// Shows what was copied for a moment, unless the user has gone on.
    fn start_flash(&mut self, cx: &mut Context<Self>) {
        if self.leaving_copy_mode.is_none() {
            return;
        }
        if !Settings::get(cx).copy_animation {
            return self.show_live();
        }
        self.copied = Some(Instant::now());
        cx.notify();
        self.leaving_copy_mode = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(FLASH).await;
            let _ = view.update(cx, |view, _| view.show_live());
        }));
    }

    /// Ends the flash of a copy before its time.
    pub(crate) fn show_live(&mut self) {
        if self.leaving_copy_mode.take().is_some() {
            self.terminal.leave_copy_mode();
        }
    }

    fn end_copy_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.copying = None;
        self.close_find(window, cx);
        cx.notify();
    }

    /// The mode and the place of the cursor, in the corner.
    pub(crate) fn render_copy_badge(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let copying = self.frame.copying.filter(|_| self.is_copying())?;
        let mode = match copying.selecting {
            None => "COPY",
            Some(Selecting::Characters) => "VISUAL",
            Some(Selecting::Lines) => "V-LINE",
            Some(Selecting::Block) => "V-BLOCK",
        };
        let surfaces = &Theme::get(cx).surfaces;
        let badge = div()
            .absolute()
            .bottom(px(8.0))
            .right(px(10.0))
            .h(px(20.0))
            .px(px(9.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .rounded_full()
            .bg(surfaces.key_mode)
            .text_color(surfaces.on_key_mode)
            .text_role(TextRole::Heading)
            .child(mode)
            .child(format!("{}:{}", copying.line, copying.column));
        Some(badge.into_any_element())
    }
}
