//! One choice of a list that opens under a button.

use super::{OnChange, focus_ring};
use crate::{Elevation, Icon, Target, TextRole, Theme, Typography, popup};
use gpui::{
    Anchor, App, ClickEvent, Div, ElementId, Entity, FocusHandle, IntoElement, KeyDownEvent,
    MouseDownEvent, ParentElement, Pixels, RenderOnce, ScrollHandle, SharedString, Stateful,
    Styled, Window, anchored, deferred, div, prelude::*, px,
};
use std::rc::Rc;

const ROW: Pixels = px(26.);
const MOST_ROWS: f32 = 12.;

/// `selected` is the place of the choice in `labels`. `None` when it is not there.
pub fn menu_button(
    id: impl Into<ElementId>,
    labels: impl IntoIterator<Item = impl Into<SharedString>>,
    selected: Option<usize>,
) -> MenuButton {
    MenuButton {
        id: id.into(),
        labels: labels.into_iter().map(Into::into).collect(),
        selected,
        shown: None,
        on_change: None,
        on_try: None,
    }
}

#[derive(IntoElement)]
pub struct MenuButton {
    id: ElementId,
    labels: Rc<[SharedString]>,
    selected: Option<usize>,
    shown: Option<SharedString>,
    on_change: Option<OnChange<usize>>,
    on_try: Option<OnChange<Option<usize>>>,
}

impl MenuButton {
    /// What the button says when nothing of the list is selected.
    pub fn shown(mut self, shown: impl Into<SharedString>) -> Self {
        self.shown = Some(shown.into());
        self
    }

    pub fn on_change(mut self, f: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }

    /// Called with each choice that the user goes over, then with `None` if the menu closes
    /// without a choice. For [`crate::preview_settings`] and [`crate::cancel_preview`].
    pub fn on_try(mut self, f: impl Fn(Option<usize>, &mut Window, &mut App) + 'static) -> Self {
        self.on_try = Some(Rc::new(f));
        self
    }
}

/// What stays from one drawing to the next.
struct Menu {
    focus: FocusHandle,
    scroll: ScrollHandle,
    button: Target,
    /// The row under the pointer or the arrows. `None`: the menu is closed.
    open: Option<usize>,
    /// The choice when it opened: a try can change the setting.
    chosen: Option<usize>,
}

/// What the handlers need.
#[derive(Clone)]
struct Handle {
    menu: Entity<Menu>,
    labels: Rc<[SharedString]>,
    selected: Option<usize>,
    on_change: Option<OnChange<usize>>,
    on_try: Option<OnChange<Option<usize>>>,
}

impl Handle {
    fn opened(&self, cx: &App) -> Option<usize> {
        self.menu.read(cx).open
    }

    fn set(&self, open: Option<usize>, cx: &mut App) {
        self.menu.update(cx, |menu, cx| {
            menu.open = open;
            cx.notify();
        });
    }

    fn open(&self, cx: &mut App) {
        if self.labels.is_empty() {
            return;
        }
        let row = self.selected.unwrap_or(0);
        self.menu.read(cx).scroll.scroll_to_item(row);
        let chosen = self.selected;
        self.menu.update(cx, |menu, _| menu.chosen = chosen);
        self.set(Some(row), cx);
    }

    fn close(&self, window: &mut Window, cx: &mut App) {
        if self.opened(cx).is_some() {
            self.set(None, cx);
            if let Some(on_try) = &self.on_try {
                on_try(None, window, cx);
            }
        }
    }

    fn go(&self, row: usize, window: &mut Window, cx: &mut App) {
        if self.opened(cx) != Some(row) {
            self.set(Some(row), cx);
            if let Some(on_try) = &self.on_try {
                on_try(Some(row), window, cx);
            }
        }
    }

    fn choose(&self, row: usize, window: &mut Window, cx: &mut App) {
        self.close(window, cx);
        if let Some(on_change) = &self.on_change {
            on_change(row, window, cx);
        }
    }

    fn clicked(&self, event: &ClickEvent, window: &mut Window, cx: &mut App) {
        match (self.opened(cx), event) {
            (None, _) => self.open(cx),
            (Some(row), ClickEvent::Keyboard(_)) => self.choose(row, window, cx),
            (Some(_), _) => self.close(window, cx),
        }
    }

    fn key(&self, event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
        let key = event.keystroke.key.as_str();
        let Some(row) = self.opened(cx) else {
            if matches!(key, "up" | "down") {
                cx.stop_propagation();
                self.open(cx);
            }
            return;
        };
        let last = self.labels.len() - 1;
        let row = match key {
            "escape" => {
                cx.stop_propagation();
                return self.close(window, cx);
            }
            "up" => row.saturating_sub(1),
            "down" => (row + 1).min(last),
            "home" | "pageup" => 0,
            "end" | "pagedown" => last,
            letter => match next_with(&self.labels, letter, row) {
                Some(row) => row,
                None => return,
            },
        };
        cx.stop_propagation();
        self.menu.read(cx).scroll.scroll_to_item(row);
        self.go(row, window, cx);
    }
}

/// The next choice that starts with this letter, around the end of the list.
fn next_with(labels: &[SharedString], letter: &str, from: usize) -> Option<usize> {
    if letter.chars().count() != 1 {
        return None;
    }
    let mut rows = (1..=labels.len()).map(|step| (from + step) % labels.len());
    rows.find(|row| labels[*row].to_lowercase().starts_with(letter))
}

impl RenderOnce for MenuButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let menu = window.use_keyed_state(self.id.clone(), cx, |_, cx| Menu {
            focus: cx.focus_handle().tab_stop(true),
            scroll: ScrollHandle::new(),
            button: Target::default(),
            open: None,
            chosen: None,
        });
        let handle = Handle {
            menu: menu.clone(),
            labels: self.labels.clone(),
            selected: self.selected,
            on_change: self.on_change,
            on_try: self.on_try,
        };
        let Menu {
            focus,
            button,
            open,
            ..
        } = menu.read(cx);
        let (focus, target, open) = (focus.clone(), button.clone(), *open);
        // Tab or another window took the focus away.
        if open.is_some() && !focus.is_focused(window) {
            let handle = handle.clone();
            window.defer(cx, move |window, cx| handle.close(window, cx));
        }
        let label = self.selected.and_then(|row| self.labels.get(row)).cloned();
        let label = label.or(self.shown).unwrap_or_default();
        let list = open.map(|row| list(&handle, row, &target, window, cx));

        let surfaces = &Theme::get(cx).surfaces;
        let (clicked, pressed) = (handle.clone(), handle);
        let arrows = Icon::ChevronsUpDown.view(px(12.));
        let arrows = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(16.))
            .rounded(px(4.))
            .bg(surfaces.text.opacity(0.12))
            .child(arrows.text_color(surfaces.text));
        div()
            .id(self.id)
            .relative()
            .track_focus(&focus)
            .flex()
            .items_center()
            .gap(px(4.))
            .h(px(20.))
            .max_w(px(240.))
            .pl(px(4.))
            .rounded(px(5.))
            .text_role(TextRole::Row)
            .text_color(surfaces.text)
            .focus_visible(|button| button.shadow(focus_ring(cx)))
            .on_click(move |event, window, cx| clicked.clicked(event, window, cx))
            .on_key_down(move |event, window, cx| pressed.key(event, window, cx))
            .child(target.mark())
            .child(div().truncate().child(label))
            .child(arrows)
            .children(list)
    }
}

/// The open list, over everything else.
fn list(
    handle: &Handle,
    open: usize,
    button: &Target,
    window: &Window,
    cx: &App,
) -> impl IntoElement + use<> {
    let chosen = handle.menu.read(cx).chosen;
    let rows = handle.labels.iter().enumerate();
    let rows: Vec<_> = rows
        .map(|(row, label)| item(handle, row, label, row == open, chosen == Some(row), cx))
        .collect();
    let height = ROW * (rows.len() as f32).min(MOST_ROWS);
    let rows = div()
        .id("rows")
        .flex()
        .flex_col()
        .max_h(height)
        .overflow_y_scroll()
        .track_scroll(&handle.menu.read(cx).scroll)
        .children(rows);
    let (closing, button) = (handle.clone(), button.clone());
    let list = popup(Elevation::Popup, window, cx)
        .rounded(px(12.))
        .occlude()
        .min_w(px(140.))
        .p(px(5.))
        .text_role(TextRole::Row)
        .on_mouse_down_out(move |event: &MouseDownEvent, window, cx| {
            // The button closes it by itself.
            let is_button = button
                .bounds()
                .is_some_and(|it| it.contains(&event.position));
            if !is_button {
                closing.close(window, cx);
            }
        })
        .child(rows);
    let list = anchored()
        .anchor(Anchor::TopRight)
        .snap_to_window_with_margin(px(8.))
        .child(list);
    div()
        .absolute()
        .right_0()
        .top(px(24.))
        .child(deferred(list).with_priority(1))
}

fn item(
    handle: &Handle,
    row: usize,
    label: &SharedString,
    is_open: bool,
    is_chosen: bool,
    cx: &App,
) -> Stateful<Div> {
    let surfaces = &Theme::get(cx).surfaces;
    let check = is_chosen.then(|| Icon::Check.view(px(12.)));
    let color = match is_open {
        true => surfaces.on_selection,
        false => surfaces.text,
    };
    let (chosen, tried) = (handle.clone(), handle.clone());
    div()
        .id(row)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .h(ROW)
        .px(px(6.))
        .rounded(px(7.))
        .text_color(color)
        .when(is_open, |item| item.bg(surfaces.selection))
        .on_mouse_move(move |_, window, cx| tried.go(row, window, cx))
        .on_click(move |_, window, cx| {
            // Not a click on the button too.
            cx.stop_propagation();
            chosen.choose(row, window, cx);
        })
        .child(
            div()
                .w(px(12.))
                .children(check.map(|check| check.text_color(color))),
        )
        .child(label.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_goes_to_the_next_choice_that_starts_with_it() {
        let labels = ["Nord", "Dracula", "Night Owl"].map(SharedString::from);
        assert_eq!(next_with(&labels, "n", 0), Some(2));
        assert_eq!(next_with(&labels, "n", 2), Some(0));
        assert_eq!(next_with(&labels, "d", 1), Some(1));
        assert_eq!(next_with(&labels, "x", 0), None);
        assert_eq!(next_with(&labels, "shift", 0), None);
    }
}
