//! The list under its button, with a filter that has the keyboard.

use super::row::{Look, heading, nothing, row};
use crate::core::{Entry, Group};
use crate::window_frame::content_bounds;
use crate::workspace::{Named, Workspace};
use dinorex_ui::picker::Move;
use dinorex_ui::picker::keys::{Command, command};
use dinorex_ui::{
    Elevation, Icon, Motion, Settings, TextRole, Theme, ToolbarPlacement, Typography, popup,
    scaled, text_field,
};
use gpui::{
    AnyElement, App, AppContext, Context, Entity, Focusable, KeystrokeEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, Pixels, Point, ScrollHandle, Subscription, Window, deferred,
    div, prelude::*, px,
};
use gpui_base::input::{InputEvent, InputState};
use gpui_base::motion::Presence;
use rex_client::BlockId;

const WIDTH: Pixels = px(300.);
const PADDING: Pixels = px(5.);
/// Between the button and the list.
const GAP: Pixels = px(4.);
/// How much of the window it can take.
const MOST: f32 = 0.7;
const FIELD: Pixels = px(30.);
/// How many rows Page Down moves by.
const PAGE: isize = 5;

pub struct ActivityPopup {
    workspace: Entity<Workspace>,
    filter: Entity<InputState>,
    selected: Option<BlockId>,
    scroll: ScrollHandle,
    /// The selection has moved with the keys: the row must be on screen.
    reveal: bool,
    pointer: Point<Pixels>,
    /// It fades out, and takes no more keys.
    closing: bool,
    _events: [Subscription; 3],
}

impl Workspace {
    pub fn activity_popup(&self) -> Option<&Entity<ActivityPopup>> {
        self.activity_popup
            .as_ref()
            .filter(|_| !self.activity_closes)
    }

    pub fn open_activity_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_popup(window, cx);
        self.close_palette(window, cx);
        self.stop_sequence(cx);
        let groups = self.activity("", cx);
        let first = groups.first().and_then(|group| group.entries.first());
        let first = first.map(|entry| entry.pane.clone());
        let workspace = cx.entity();
        self.activity_popup = Some(cx.new(|cx| ActivityPopup::new(workspace, first, window, cx)));
        self.activity_closes = false;
        cx.notify();
    }

    pub fn close_activity_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.activity_popup().cloned() else {
            return;
        };
        self.activity_closes = true;
        let field = open.update(cx, |popup, cx| {
            popup.closing = true;
            popup.filter.focus_handle(cx)
        });
        // A click outside has already given the keyboard to something else.
        if field.is_focused(window) || window.focused(cx).is_none() {
            self.take_focus(window, cx);
        }
        cx.notify();
    }
}

impl ActivityPopup {
    fn new(
        workspace: Entity<Workspace>,
        selected: Option<BlockId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter"));
        filter.update(cx, |filter, cx| filter.focus(window, cx));
        let typed = cx.subscribe_in(&filter, window, |this, _, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.selected = None;
                this.reveal = true;
                cx.notify();
            }
        });
        // Before the shortcuts of the app, which may use the same keys.
        let popup = cx.weak_entity();
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            let used = popup.update(cx, |this, cx| this.key(event, window, cx));
            if used.unwrap_or(false) {
                cx.stop_propagation();
            }
        });
        let changes = cx.observe(&workspace, |_, _, cx| cx.notify());
        Self {
            workspace,
            filter,
            selected,
            scroll: ScrollHandle::new(),
            reveal: false,
            pointer: window.mouse_position(),
            closing: false,
            _events: [typed, keys, changes],
        }
    }

    fn groups(&self, cx: &App) -> Vec<Group> {
        let filter = self.filter.read(cx).value().trim().to_lowercase();
        self.workspace.read(cx).activity(&filter, cx)
    }

    /// The selected row, or the first one when it has gone.
    fn chosen<'a>(&self, groups: &'a [Group]) -> Option<&'a Entry> {
        let entries = || groups.iter().flat_map(|group| &group.entries);
        let selected = entries().find(|entry| Some(&entry.pane) == self.selected.as_ref());
        selected.or_else(|| entries().next())
    }

    /// Whether the popup used the key.
    fn key(&mut self, event: &KeystrokeEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.closing || !self.filter.focus_handle(cx).is_focused(window) {
            return false;
        }
        let keys = &event.keystroke;
        let opens_window = keys.key == "enter" && keys.modifiers == gpui::Modifiers::control();
        let vim = Settings::get(cx).vim_motions_in_lists;
        match command(keys, vim) {
            Some(Command::Move(by)) => self.move_by(by, cx),
            Some(Command::Tab) => self.move_by(Move::Down, cx),
            Some(Command::Choose) if !event.is_held => self.open(false, window, cx),
            Some(Command::Choose) => {}
            Some(Command::Back) => self.leave(window, cx, |_, _, _| {}),
            None if opens_window => self.open(true, window, cx),
            Some(Command::Delete) | None => return false,
        }
        true
    }

    pub fn move_by(&mut self, by: Move, cx: &mut Context<Self>) {
        let groups = self.groups(cx);
        let panes = groups.iter().flat_map(|group| &group.entries);
        let panes: Vec<_> = panes.map(|entry| &entry.pane).collect();
        let chosen = self.chosen(&groups).map(|entry| &entry.pane);
        let here = panes.iter().position(|pane| Some(*pane) == chosen);
        let Some(index) = here.map(|here| moved(here, by, panes.len())) else {
            return;
        };
        self.selected = Some(panes[index].clone());
        self.reveal = true;
        cx.notify();
    }

    /// Closes the popup, then does the rest. Not now: the workspace also changes the popup.
    fn leave(
        &self,
        window: &mut Window,
        cx: &mut App,
        then: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
    ) {
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            workspace.update(cx, |workspace, cx| {
                workspace.close_activity_popup(window, cx);
                then(workspace, window, cx);
            })
        });
    }

    fn open(&mut self, in_window: bool, window: &mut Window, cx: &mut Context<Self>) {
        let groups = self.groups(cx);
        let Some(entry) = self.chosen(&groups).cloned() else {
            return;
        };
        self.leave(window, cx, move |workspace, _, cx| match in_window {
            true => workspace.tab_to_new_window(entry.session, entry.tab, cx),
            false => workspace.go_to_pane(&entry.session, &entry.pane, cx),
        });
    }

    fn row(&self, entry: &Entry, is_chosen: bool, cx: &mut Context<Self>) -> AnyElement {
        let look = if is_chosen {
            Look::Selected
        } else {
            Look::Plain
        };
        let (pane, clicked, named) = (entry.pane.clone(), entry.pane.clone(), named(entry));
        row(entry, look, cx)
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                // A list that scrolls under a pointer that is still must not select.
                let moved = std::mem::replace(&mut this.pointer, event.position) != event.position;
                if moved && this.selected.as_ref() != Some(&pane) {
                    this.selected = Some(pane.clone());
                    cx.notify();
                }
            }))
            .on_click(
                cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                    // The list can have moved since the pointer selected a row.
                    this.selected = Some(clicked.clone());
                    this.open(event.modifiers().control, window, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    let (named, at) = (named.clone(), event.position);
                    this.leave(window, cx, move |workspace, window, cx| {
                        workspace.open_menu(named, at, window, cx)
                    });
                }),
            )
            .into_any_element()
    }

    fn field(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let input = text_field(&self.filter, cx);
        let surfaces = &Theme::get(cx).surfaces;
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(7.))
            .h(FIELD)
            .mt(PADDING)
            .px(px(8.))
            .rounded(FIELD / 2.)
            .bg(surfaces.popup_field)
            .text_role(TextRole::Row)
            .child(
                Icon::Filter
                    .view(px(15.))
                    .text_color(surfaces.text_secondary),
            )
            .child(div().flex_1().min_w_0().child(input))
    }
}

/// What the menu of a row is about.
pub fn named(entry: &Entry) -> Named {
    Named::Pane(entry.session.clone(), entry.pane.clone())
}

/// The next row goes around the ends, a page does not.
fn moved(here: usize, by: Move, count: usize) -> usize {
    let last = count as isize - 1;
    let here = here as isize;
    let to = match by {
        Move::Down if here == last => 0,
        Move::Up if here == 0 => last,
        Move::Down => here + 1,
        Move::Up => here - 1,
        Move::PageDown => (here + PAGE).min(last),
        Move::PageUp => (here - PAGE).max(0),
        Move::First => 0,
        Move::Last => last,
    };
    to as usize
}

impl Render for ActivityPopup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let groups = self.groups(cx);
        let chosen = self.chosen(&groups).map(|entry| entry.pane.clone());
        let mut rows = Vec::new();
        for (index, group) in groups.iter().enumerate() {
            rows.push(heading(group, index == 0, cx).into_any_element());
            for entry in &group.entries {
                let is_chosen = Some(&entry.pane) == chosen.as_ref();
                if is_chosen && std::mem::take(&mut self.reveal) {
                    // The first row brings its heading with it.
                    let row = if rows.len() == 1 { 0 } else { rows.len() };
                    self.scroll.scroll_to_item(row);
                }
                rows.push(self.row(entry, is_chosen, cx));
            }
        }
        let is_filtered = !self.filter.read(cx).value().is_empty();
        let empty = rows.is_empty().then(|| nothing(is_filtered, cx));
        let room = content_bounds(window).size.height * MOST - FIELD - PADDING * 3.;
        let list = div()
            .id("activity-list")
            .flex()
            .flex_col()
            .max_h(room)
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(rows)
            .children(empty);
        let opener = self.workspace.read(cx).openers.activity.clone();
        popup(Elevation::Popup, window, cx)
            .id("activity-popup")
            .occlude()
            .flex()
            .flex_col()
            .w(WIDTH)
            .p(PADDING)
            .child(list)
            .child(self.field(cx))
            // The filter keeps the focus.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            // The click goes on to what is under the pointer.
            .on_mouse_down_out(
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    let button = opener.bounds();
                    if !button.is_some_and(|button| button.contains(&event.position)) {
                        this.leave(window, cx, |_, _, _| {});
                    }
                }),
            )
    }
}

/// The popup at its place, by its button.
pub fn layer(
    workspace: &Entity<Workspace>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let state = workspace.read(cx);
    let popup = state.activity_popup.clone()?;
    let button = state.openers.activity.bounds()?;
    let is_open = !state.activity_closes;
    let motion = match is_open {
        true => Motion::PopupIn,
        false => Motion::PopupOut,
    };
    let presence = Presence::new(format!("activity-{}", popup.entity_id()), is_open)
        .transition(motion.transition(Settings::get(cx).animation))
        .sample(window, cx);
    if !presence.should_render() {
        workspace.update(cx, |workspace, _| workspace.activity_popup = None);
        return None;
    }
    let shown = presence.progress;
    let all = content_bounds(window);
    let place = div().absolute().right(all.right() - button.right());
    let list = |corner| scaled(popup, 0.97 + 0.03 * shown, shown).around(1., corner);
    let place = match Settings::get(cx).toolbar_placement {
        ToolbarPlacement::Below => {
            let bottom = all.bottom() - button.top() + GAP;
            place.bottom(bottom).child(list(1.))
        }
        _ => place.top(button.bottom() - all.top() + GAP).child(list(0.)),
    };
    let over = div().absolute().inset_0();
    Some(deferred(over.child(place)).into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_go_around_and_pages_stop_at_the_ends() {
        assert_eq!(moved(2, Move::Down, 3), 0);
        assert_eq!(moved(0, Move::Up, 3), 2);
        assert_eq!(moved(1, Move::PageDown, 3), 2);
        assert_eq!(moved(1, Move::PageUp, 3), 0);
        assert_eq!(moved(0, Move::Down, 1), 0);
    }
}
