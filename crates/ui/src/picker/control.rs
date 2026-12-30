//! The pages of a picker, and what the keys and the mouse do to them.

use super::keys::{self, Command};
use super::list::{Content, Move};
use super::state::{PageState, RowId};
use super::{Item, Kind, Mode, Page, Section, Sizes};
use crate::{Settings, Target};
use gpui::{
    Context, Entity, EntityInputHandler, EventEmitter, Focusable, KeystrokeEvent, Modifiers,
    Pixels, Point, SharedString, Size, Subscription, Window, prelude::*, px,
};
use gpui_base::input::{InputEvent, InputState};

/// What happened, and on which page. Items are named by their id.
#[derive(Clone, Debug, PartialEq)]
pub enum PickerEvent {
    /// The text of the field changed.
    Typed {
        page: SharedString,
        text: SharedString,
    },
    /// Another item is selected, on a page that previews.
    Previewed {
        page: SharedString,
        item: SharedString,
    },
    Chosen {
        page: SharedString,
        item: SharedString,
    },
    /// One of the actions of the page, also on an item that is disabled.
    Acted {
        page: SharedString,
        item: SharedString,
        action: SharedString,
    },
    /// The user wants another part of the page. The caller gives it with `update_page`.
    Scoped { page: SharedString, scope: usize },
    /// The ticked items of a page where several can be chosen, maybe none.
    Confirmed {
        page: SharedString,
        items: Vec<SharedString>,
    },
    /// The typed text is the answer.
    Entered {
        page: SharedString,
        text: SharedString,
    },
    /// An item that is disabled was chosen. The picker already shows the reason.
    Refused {
        page: SharedString,
        item: SharedString,
        reason: SharedString,
    },
    /// The user left the page without choosing. What it previewed must be undone.
    Cancelled { page: SharedString },
    /// The picker must go away. Each of its pages was cancelled before.
    Dismissed { by_click: bool },
}

pub struct Picker {
    pub(super) kind: Kind,
    pub(super) field: Entity<InputState>,
    /// The last one is shown. There is always one.
    pages: Vec<PageState>,
    /// Why the row that was just chosen cannot be.
    pub(super) refusal: Option<SharedString>,
    pub(super) room: Option<Size<Pixels>>,
    pub(super) opener: Option<Target>,
    /// The height of the list on the last frame, for Page Up and Page Down.
    pub(super) viewport: Pixels,
    pointer: Point<Pixels>,
    dismissed: bool,
    _subscriptions: [Subscription; 2],
}

/// A row of the last frame. The mouse acts on it when the items may have changed already.
#[derive(Clone)]
pub(super) struct Shown {
    page: SharedString,
    row: RowId,
}

impl EventEmitter<PickerEvent> for Picker {}

impl Focusable for Picker {
    fn focus_handle(&self, cx: &gpui::App) -> gpui::FocusHandle {
        self.field.focus_handle(cx)
    }
}

impl Picker {
    /// Opens on `page`, and takes the focus.
    pub fn new(kind: Kind, page: Page, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| InputState::new(window, cx));
        let typed = cx.subscribe_in(&field, window, |this, _, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.typed(cx);
            }
        });
        // Before the shortcuts of the app, which may use the same keys.
        let picker = cx.weak_entity();
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            let used = picker.update(cx, |this, cx| this.key(event, window, cx));
            if used.unwrap_or(false) {
                cx.stop_propagation();
            }
        });
        let mut picker = Self {
            kind,
            field,
            pages: vec![PageState::new(page, kind.sizes())],
            refusal: None,
            room: None,
            opener: None,
            viewport: px(0.),
            pointer: window.mouse_position(),
            dismissed: false,
            _subscriptions: [typed, keys],
        };
        picker.show_page(true, window, cx);
        picker
    }

    /// The size of the element the picker is in, when it is not the whole window.
    pub fn set_room(&mut self, room: Size<Pixels>) {
        self.room = Some(room);
    }

    /// The button that opens and closes the picker. A click on it is not a click outside.
    pub fn set_opener(&mut self, opener: Target) {
        self.opener = Some(opener);
    }

    pub fn page(&self) -> &Page {
        &self.current().page
    }

    pub fn input(&self) -> &Entity<InputState> {
        &self.field
    }

    pub fn text(&self) -> &SharedString {
        &self.current().typed
    }

    /// Opens a page over the current one.
    pub fn open(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.pages.push(PageState::new(page, self.sizes()));
        self.show_page(true, window, cx);
    }

    /// Goes back without `Cancelled`, for example after a choice. The first page stays.
    pub fn close_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pages.len() > 1 {
            self.pages.pop();
            self.show_page(false, window, cx);
        }
    }

    /// Takes a page away without `Cancelled`, even if another one is over it.
    pub fn remove_page(&mut self, page: &str, window: &mut Window, cx: &mut Context<Self>) {
        let is_shown = self.page().id == page;
        if is_shown {
            self.close_page(window, cx);
        } else {
            self.pages.retain(|state| state.page.id != page);
        }
    }

    /// Changes a page with the same id, even if another one is over it. The typed text stays.
    pub fn update_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        let id = page.id.clone();
        let known = self.pages.iter().find(|state| state.page.id == id);
        if known.is_none_or(|state| state.page == page) {
            return;
        }
        let placeholder = page.placeholder.clone();
        self.change(&id, cx, |state| state.update(page));
        if self.page().id == id {
            self.field.update(cx, |field, cx| {
                field.set_placeholder(placeholder, window, cx)
            });
        }
    }

    /// Changes the items of a page, even if another one is over it.
    pub fn set_sections(&mut self, page: &str, sections: Vec<Section>, cx: &mut Context<Self>) {
        self.change(page, cx, |page| page.set_sections(sections));
    }

    pub fn set_loading(&mut self, page: &str, loading: bool, cx: &mut Context<Self>) {
        self.change(page, cx, |state| state.page.loading = loading);
    }

    /// Says why the last answer is not taken, until the selection changes.
    pub fn refuse(&mut self, reason: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.refusal = Some(reason.into());
        cx.notify();
    }

    /// For the shortcuts that move in lists.
    pub fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        self.move_by(if forward { Move::Down } else { Move::Up }, cx);
    }

    /// Why the typed text cannot be confirmed, until it changes.
    pub fn set_invalid(
        &mut self,
        page: &str,
        reason: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.change(page, cx, |state| state.invalid = reason);
    }

    /// Changes the typed text of the current page, as if the user did.
    pub fn set_text(
        &mut self,
        text: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = text.into();
        self.field
            .update(cx, |field, cx| field.set_value(text, window, cx));
        self.typed(cx);
    }

    fn change(&mut self, page: &str, cx: &mut Context<Self>, change: impl FnOnce(&mut PageState)) {
        let before = self.selected_id();
        if let Some(state) = self.pages.iter_mut().find(|state| state.page.id == page) {
            change(state);
        }
        self.selection_changed(before, cx);
    }

    pub(super) fn current(&self) -> &PageState {
        self.pages.last().expect("a picker has a page")
    }

    pub(super) fn current_mut(&mut self) -> &mut PageState {
        self.pages.last_mut().expect("a picker has a page")
    }

    pub(super) fn depth(&self) -> usize {
        self.pages.len()
    }

    pub(super) fn sizes(&self) -> Sizes {
        self.kind.sizes()
    }

    /// Puts the text of the page in the field.
    fn show_page(&mut self, is_new: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.refusal = None;
        let state = self.current();
        let (text, placeholder) = (state.typed.clone(), state.page.placeholder.clone());
        let is_secret = state.page.secret;
        self.field.update(cx, |field, cx| {
            field.set_masked(is_secret, window, cx);
            field.set_placeholder(placeholder, window, cx);
            field.set_value(text, window, cx);
            if is_new {
                field.select_all(window, cx);
            }
            field.focus(window, cx);
        });
        cx.notify();
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        let text = self.field.read(cx).value();
        let before = self.selected_id();
        self.current_mut().type_text(text.clone());
        let page = self.page().id.clone();
        cx.emit(PickerEvent::Typed { page, text });
        self.selection_changed(before, cx);
    }

    fn selected_id(&self) -> Option<SharedString> {
        let item = self.current().selected_item();
        item.map(|item| item.id.clone())
    }

    /// Call it after a change of the current page.
    fn selection_changed(&mut self, before: Option<SharedString>, cx: &mut Context<Self>) {
        let selected = self.selected_id();
        if selected != before {
            self.refusal = None;
            if let Some(item) = selected.filter(|_| self.page().previews) {
                let page = self.page().id.clone();
                cx.emit(PickerEvent::Previewed { page, item });
            }
        }
        cx.notify();
    }

    /// Whether the picker used the key.
    fn key(&mut self, event: &KeystrokeEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.dismissed || !self.field.focus_handle(cx).is_focused(window) {
            return false;
        }
        let composes = self.field.update(cx, |field, cx| {
            field.marked_text_range(window, cx).is_some()
        });
        if composes {
            return false;
        }
        // A key kept down since another page, or since before the picker, chooses nothing here.
        let (keys, repeats) = (&event.keystroke, event.is_held);
        let vim = Settings::get(cx).vim_motions_in_lists;
        let command = keys::command(keys, vim);
        let is_guarded = self.page().guarded;
        if self.current_mut().is_hurried() && (is_guarded || keys.key == "enter") {
            return true;
        }
        // The field has it, even when it is also the key of an action.
        if command == Some(Command::Delete) && !self.current().typed.is_empty() {
            return false;
        }
        if let Some(action) = self.action(|wanted| keys::are(keys, wanted)) {
            if !repeats {
                self.act(action, cx);
            }
            return true;
        }
        if self.current().has_ticks() && keys::are(keys, CONFIRM_KEYS) {
            if !repeats {
                self.confirm(cx);
            }
            return true;
        }
        let scopes = self.page().scopes.len();
        if let Some(number) = keys::number(keys).filter(|number| *number <= scopes) {
            self.show_scope(number - 1, cx);
            return true;
        }
        if self.page().numbered
            && let Some(number) = keys::number(keys)
        {
            if let Some(row) = self.current().numbered(number).filter(|_| !repeats) {
                self.choose(row, cx);
            }
            return true;
        }
        match command {
            // With one row at most, Home and End are more useful in the text.
            Some(Command::Move(Move::First | Move::Last)) if self.current().list.rows.len() < 2 => {
                return false;
            }
            Some(Command::Move(by)) => self.move_by(by, cx),
            Some(Command::Tab) => self.tab(window, cx),
            Some(Command::Choose) if !repeats => {
                if let Some(row) = self.current().selected {
                    self.choose(row, cx);
                }
            }
            Some(Command::Back) if !repeats => self.back(window, cx),
            Some(Command::Choose | Command::Back) => {}
            Some(Command::Delete) => {
                if self.depth() == 1 {
                    return false;
                }
                if !repeats {
                    self.back(window, cx);
                }
            }
            None => return false,
        }
        true
    }

    fn move_by(&mut self, by: Move, cx: &mut Context<Self>) {
        let before = self.selected_id();
        let viewport = self.viewport;
        self.current_mut().move_by(by, viewport);
        self.selection_changed(before, cx);
    }

    pub(super) fn show_scope(&mut self, scope: usize, cx: &mut Context<Self>) {
        let page = self.page().id.clone();
        cx.emit(PickerEvent::Scoped { page, scope });
    }

    fn tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.completion().cloned() {
            Some(text) => self.set_text(text, window, cx),
            None => self.move_by(Move::Down, cx),
        }
    }

    /// An item that cannot be chosen completes nothing.
    fn completion(&self) -> Option<&SharedString> {
        let item = self.current().selected_item();
        item.filter(|item| item.disabled.is_none())?
            .completion
            .as_ref()
    }

    /// What Tab would add to the typed text.
    pub(super) fn completed_by(&self) -> Option<SharedString> {
        let state = self.current();
        let rest = self.completion()?.strip_prefix(state.typed.as_str())?;
        (!rest.is_empty() && !state.typed.is_empty()).then(|| rest.to_owned().into())
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.depth() == 1 {
            return self.dismiss(false, cx);
        }
        let page = self.page().id.clone();
        self.close_page(window, cx);
        cx.emit(PickerEvent::Cancelled { page });
    }

    /// Leaves every page, the last one first.
    pub fn dismiss(&mut self, by_click: bool, cx: &mut Context<Self>) {
        if self.dismissed {
            return;
        }
        self.dismissed = true;
        for state in self.pages.iter().rev() {
            let page = state.page.id.clone();
            cx.emit(PickerEvent::Cancelled { page });
        }
        cx.emit(PickerEvent::Dismissed { by_click });
    }

    /// A list that opens or scrolls under a pointer that is still must not select.
    pub(super) fn pointer_moved(&mut self, to: Point<Pixels>) -> bool {
        let moved = self.pointer != to;
        self.pointer = to;
        moved
    }

    pub(super) fn shown(&self, row: RowId) -> Shown {
        let page = self.page().id.clone();
        Shown { page, row }
    }

    fn find(&self, shown: &Shown) -> Option<usize> {
        let state = self.current();
        let is_there = state.page.id == shown.page;
        is_there.then(|| state.find(&shown.row))?
    }

    pub(super) fn hover(&mut self, shown: &Shown, cx: &mut Context<Self>) {
        let row = self.find(shown);
        if let Some(row) = row.filter(|row| self.current().selected != Some(*row)) {
            let before = self.selected_id();
            self.current_mut().select(row);
            self.selection_changed(before, cx);
        }
    }

    pub(super) fn click(&mut self, shown: &Shown, modifiers: Modifiers, cx: &mut Context<Self>) {
        let Some(row) = self.find(shown).filter(|_| !self.dismissed) else {
            return;
        };
        self.hover(shown, cx);
        match self.action(|wanted| keys::are_click(modifiers, wanted)) {
            Some(action) => self.act(action, cx),
            None => self.choose(row, cx),
        }
    }

    fn action(&self, is_wanted: impl Fn(&'static str) -> bool) -> Option<SharedString> {
        let mut actions = self.page().actions.iter();
        let action = actions.find(|action| is_wanted(action.keys));
        action.map(|action| action.id.clone())
    }

    fn act(&mut self, action: SharedString, cx: &mut Context<Self>) {
        if let Some(item) = self.selected_id() {
            let page = self.page().id.clone();
            cx.emit(PickerEvent::Acted { page, item, action });
        }
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        let items = self.current().ticked();
        let page = self.page().id.clone();
        cx.emit(PickerEvent::Confirmed { page, items });
    }

    fn choose(&mut self, row: usize, cx: &mut Context<Self>) {
        let state = self.current();
        let page = state.page.id.clone();
        let item = match &state.list.rows[row].content {
            Content::Typed => return self.enter_text(cx),
            content => state.item(content),
        };
        let Some(Item { id, disabled, .. }) = item.cloned() else {
            return;
        };
        if let Some(reason) = disabled {
            self.refusal = Some(reason.clone());
            let item = id;
            cx.emit(PickerEvent::Refused { page, item, reason });
        } else if matches!(state.page.mode, Mode::Several { .. }) {
            self.current_mut().toggle_tick(id);
        } else {
            cx.emit(PickerEvent::Chosen { page, item: id });
        }
        cx.notify();
    }

    fn enter_text(&mut self, cx: &mut Context<Self>) {
        let state = self.current();
        if state.invalid.is_some() {
            self.refusal = state.invalid.clone();
        } else {
            let (page, text) = (state.page.id.clone(), state.typed.clone());
            cx.emit(PickerEvent::Entered { page, text });
        }
        cx.notify();
    }
}

/// Confirms the ticked items.
pub(super) const CONFIRM_KEYS: &str = "ctrl-enter";

#[cfg(test)]
#[path = "control_tests.rs"]
mod tests;
