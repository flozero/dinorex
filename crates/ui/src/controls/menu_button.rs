//! One choice of a list that opens under a button.

use super::{OnChange, focus_ring};
use crate::{
    Elevation, Icon, ShowBar, Target, TextRole, Theme, Typography, popup, scroll_bar, text_width,
};
use gpui::{
    Anchor, App, ClickEvent, Div, ElementId, Entity, FocusHandle, IntoElement, KeyDownEvent,
    MouseDownEvent, ParentElement, Pixels, RenderOnce, ScrollStrategy, SharedString, Stateful,
    Styled, UniformListScrollHandle, Window, anchored, deferred, div, prelude::*, px, uniform_list,
};
use std::rc::Rc;
use std::time::{Duration, Instant};

const ROW: Pixels = px(26.);
const ROW_INSET: Pixels = px(6.);
const CHECK: Pixels = px(12.);
const GAP: Pixels = px(6.);
const LEAST_WIDTH: Pixels = px(110.);
const MOST_ROWS: f32 = 12.;
/// Letters typed closer than this make one word.
const TYPING: Duration = Duration::from_millis(900);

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
    scroll: UniformListScrollHandle,
    button: Target,
    /// The row under the pointer or the arrows. `None`: the menu is closed.
    open: Option<usize>,
    /// The choice when it opened: a try can change the setting.
    chosen: Option<usize>,
    /// The start of a choice, and when its last letter was typed.
    typed: Option<(String, Instant)>,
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
    /// The list can be shorter than when the menu opened: a theme was deleted.
    fn opened(&self, cx: &App) -> Option<usize> {
        let last = self.labels.len().checked_sub(1)?;
        Some(self.menu.read(cx).open?.min(last))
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
        self.menu
            .read(cx)
            .scroll
            .scroll_to_item(row, ScrollStrategy::Center);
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
            // It presses the button.
            "enter" => return,
            _ => match self.typed(event, row, cx) {
                Some(row) => row,
                None => return,
            },
        };
        cx.stop_propagation();
        self.menu
            .read(cx)
            .scroll
            .scroll_to_item(row, ScrollStrategy::Nearest);
        self.go(row, window, cx);
    }

    /// The choice that starts with the letters typed until now.
    fn typed(&self, event: &KeyDownEvent, row: usize, cx: &mut App) -> Option<usize> {
        let keys = &event.keystroke;
        let letter = keys.key_char.as_ref().filter(|_| !keys.modifiers.control)?;
        let letter = letter.to_lowercase();
        self.menu.update(cx, |menu, _| {
            let last = menu.typed.take();
            let last = last.filter(|(_, when)| when.elapsed() < TYPING);
            let mut start = last.map_or_else(String::new, |(start, _)| start);
            // The same letter again goes to the next choice.
            if start != letter {
                start.push_str(&letter);
            }
            let found = next_with(&self.labels, &start, row);
            menu.typed = Some((start, Instant::now()));
            found
        })
    }
}

/// The next choice that starts with this text, around the end of the list. One more letter can
/// stay on the same choice.
fn next_with(labels: &[SharedString], start: &str, from: usize) -> Option<usize> {
    let first = usize::from(start.chars().count() == 1);
    let mut rows = (first..first + labels.len()).map(|step| (from + step) % labels.len());
    rows.find(|row| labels[*row].to_lowercase().starts_with(start))
}

impl RenderOnce for MenuButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let menu = window.use_keyed_state(self.id.clone(), cx, |_, cx| Menu {
            focus: cx.focus_handle().tab_stop(true),
            scroll: UniformListScrollHandle::new(),
            button: Target::default(),
            open: None,
            chosen: None,
            typed: None,
        });
        let handle = Handle {
            menu: menu.clone(),
            labels: self.labels.clone(),
            selected: self.selected,
            on_change: self.on_change,
            on_try: self.on_try,
        };
        let open = handle.opened(cx);
        let Menu { focus, button, .. } = menu.read(cx);
        let (focus, target) = (focus.clone(), button.clone());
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
    let count = handle.labels.len();
    let height = ROW * (count as f32).min(MOST_ROWS);
    // Only the rows in sight are drawn, so the list cannot find its width by itself.
    let widths = handle
        .labels
        .iter()
        .map(|label| text_width(label, TextRole::Row, window));
    let width = widths.fold(LEAST_WIDTH, Pixels::max) + CHECK + GAP + ROW_INSET * 2.;
    let scroll = handle.menu.read(cx).scroll.clone();
    let drawn = handle.clone();
    let rows = uniform_list("rows", count, move |rows, _, cx| {
        let item = |row| item(&drawn, row, row == open, chosen == Some(row), cx);
        rows.map(item).collect::<Vec<_>>()
    });
    let rows = rows.w(width).h(height).track_scroll(&scroll);
    let rows = scroll_bar("bar", rows, &scroll, ShowBar::WhenMoving, cx);
    let (closing, button) = (handle.clone(), button.clone());
    let list = popup(Elevation::Popup, window, cx)
        .rounded(px(12.))
        .occlude()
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

fn item(handle: &Handle, row: usize, is_open: bool, is_chosen: bool, cx: &App) -> Stateful<Div> {
    let surfaces = &Theme::get(cx).surfaces;
    let check = is_chosen.then(|| Icon::Check.view(CHECK));
    let color = match is_open {
        true => surfaces.on_selection,
        false => surfaces.text,
    };
    let (chosen, tried) = (handle.clone(), handle.clone());
    div()
        .id(row)
        .w_full()
        .flex()
        .flex_none()
        .items_center()
        .gap(GAP)
        .h(ROW)
        .px(ROW_INSET)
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
                .w(CHECK)
                .children(check.map(|check| check.text_color(color))),
        )
        .child(handle.labels[row].clone())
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
        assert_eq!(next_with(&labels, "ni", 2), Some(2));
        assert_eq!(next_with(&labels, "nx", 2), None);
    }
}
