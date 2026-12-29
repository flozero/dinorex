//! The menu of a tab, of a session or of a pane. Its lines are actions of the list in `actions.rs`.

use crate::actions::{self, Run};
use crate::workspace::{Named, Workspace};
use dinorex_term_view::Target;
use dinorex_ui::{Settings, TextRole, Theme, Typography, popup};
use gpui::{
    App, Context, Entity, FocusHandle, KeyDownEvent, MouseButton, Pixels, Point, Window, anchored,
    div, prelude::*, px,
};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Item {
    Action { id: &'static str, enabled: bool },
    Line,
}

const fn item(id: &'static str, enabled: bool) -> Item {
    Item::Action { id, enabled }
}

/// The first lines of the menu of a terminal.
pub const EDIT: [Item; 3] = [
    item("terminal.copy", true),
    item("terminal.paste", true),
    Item::Line,
];

/// They come before, when the menu opens on a link.
pub fn link_items(target: &Target) -> Vec<Item> {
    let mut items = vec![
        item("terminal.open_link", true),
        item("terminal.copy_link", true),
    ];
    if let Target::File { .. } = target {
        items.push(item("terminal.reveal_link", true));
    }
    items.push(Item::Line);
    items
}

/// The menu of this tab, session or pane, without what makes no sense now.
pub fn items(about: &Named, workspace: &Workspace, cx: &App) -> Vec<Item> {
    let state = workspace.core().read(cx).state().clone();
    let session = about.session();
    let tabs = state
        .session(session)
        .map_or(0, |session| session.windows.len());
    let sessions = state.sessions.len();
    let place = state.sessions.iter().position(|other| other.id == *session);
    let sidebar = Settings::get(cx).toolbar_placement.is_sidebar();
    match about {
        Named::Pane(_, block) => {
            let session = state.session(session);
            let tab = session.and_then(|session| session.window_of(block));
            let several = tab.is_some_and(|tab| tab.blocks().count() > 1);
            let zoomed = tab.is_some_and(|tab| tab.tiled_zoomed_block.as_ref() == Some(block));
            let zoom = if zoomed { "pane.restore" } else { "pane.zoom" };
            vec![
                item("pane.rename", true),
                item("pane.clear", true),
                item("pane.reset", true),
                Item::Line,
                item("pane.split.right", true),
                item("pane.split.down", true),
                Item::Line,
                item("pane.float", false),
                item(zoom, several),
                item("pane.to_new_tab", several),
                Item::Line,
                item("pane.close", true),
            ]
        }
        Named::Tab(..) => vec![
            item("tab.new", true),
            item("tab.rename", true),
            Item::Line,
            item("tab.move_backward", tabs > 1),
            item("tab.move_forward", tabs > 1),
            item("tab.to_previous_session", sessions > 1),
            item("tab.to_next_session", sessions > 1),
            item("tab.merge", workspace.tabs_to_merge(cx).is_some()),
            item("tab.to_new_window", true),
            Item::Line,
            item("tab.close", true),
            item("tab.close_others", tabs > 1),
        ],
        Named::Session(_) => {
            let mut items = vec![
                item("tab.new", true),
                item("session.new", true),
                item("session.rename", true),
                Item::Line,
                item("session.move_up", place.is_some_and(|place| place > 0)),
                item(
                    "session.move_down",
                    place.is_some_and(|place| place + 1 < sessions),
                ),
                Item::Line,
            ];
            if sidebar {
                let fold = match workspace.is_collapsed(session) {
                    true => "session.expand",
                    false => "session.collapse",
                };
                items.extend([
                    item(fold, true),
                    item("session.collapse_others", sessions > 1),
                    item("session.expand_all", sessions > 1),
                    Item::Line,
                ]);
            }
            items.push(item("session.close", true));
            items
        }
    }
}

pub struct Menu {
    workspace: Entity<Workspace>,
    items: Vec<Item>,
    position: Point<Pixels>,
    selected: Option<usize>,
    focus: FocusHandle,
    opened: Instant,
}

impl Menu {
    pub fn new(
        workspace: Entity<Workspace>,
        items: Vec<Item>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            workspace,
            items,
            position,
            selected: None,
            focus,
            opened: Instant::now(),
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => self.close(window, cx),
            "down" => self.selected = step(&self.items, self.selected, true),
            "up" => self.selected = step(&self.items, self.selected, false),
            "enter" | "space" => self.run(window, cx),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.workspace
            .update(cx, |workspace, cx| workspace.close_popup(window, cx));
    }

    fn run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.selected.and_then(|index| self.items.get(index));
        let Some(Item::Action { id, enabled: true }) = selected else {
            return;
        };
        let run = actions::find(id).run;
        self.workspace.update(cx, |workspace, cx| {
            // The action is about the tab of the menu, so it runs before the menu forgets it.
            run(workspace, window, cx);
            workspace.close_menu(window, cx);
        });
    }

    fn row(&self, index: usize, item: Item, cx: &mut Context<Self>) -> gpui::AnyElement {
        let surfaces = &Theme::get(cx).surfaces;
        let Item::Action { id, enabled } = item else {
            return div()
                .h(px(1.))
                .mx(px(9.))
                .my(px(5.))
                .bg(surfaces.popup_divider)
                .into_any_element();
        };
        let selected = self.selected == Some(index) && enabled;
        let text = match (selected, enabled) {
            (true, _) => surfaces.on_selection,
            (false, true) => surfaces.text,
            (false, false) => surfaces.text_tertiary,
        };
        div()
            .id(index)
            .flex()
            .items_center()
            .h(px(24.))
            .px(px(10.))
            .rounded(px(7.))
            .text_role(TextRole::Row)
            .text_color(text)
            .when(selected, |row| row.bg(surfaces.selection))
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if this.selected != Some(index) {
                    this.selected = Some(index);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.run(window, cx)),
            )
            // The press that opens the menu can end on a line of it.
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, _, window, cx| {
                    const HELD: Duration = Duration::from_millis(250);
                    if this.opened.elapsed() > HELD {
                        this.run(window, cx);
                    }
                }),
            )
            .child(actions::find(id).title)
            .into_any_element()
    }
}

/// The next line that can be chosen.
fn step(items: &[Item], from: Option<usize>, forward: bool) -> Option<usize> {
    let count = items.len();
    let start = from.unwrap_or(if forward { count - 1 } else { 0 });
    let places = (1..=count).map(|distance| match forward {
        true => (start + distance) % count,
        false => (start + count - distance) % count,
    });
    places
        .into_iter()
        .find(|index| matches!(items[*index], Item::Action { enabled: true, .. }))
}

impl Render for Menu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows: Vec<_> = self
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| (index, *item))
            .collect();
        let rows: Vec<_> = rows
            .into_iter()
            .map(|(index, item)| self.row(index, item, cx))
            .collect();
        let menu = popup(dinorex_ui::Elevation::Popup, window, cx)
            .id("menu")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_action(|_: &Run, _, cx| cx.stop_propagation())
            .on_hover(cx.listener(|this, hovered: &bool, window, cx| {
                // A key also ends the hover, and it may be the one that selects a line.
                if !hovered && !window.last_input_was_keyboard() {
                    this.selected = None;
                    cx.notify();
                }
            }))
            .occlude()
            .rounded(px(12.))
            .min_w(px(125.))
            .p(px(5.))
            .children(rows);
        anchored()
            .position(self.position)
            .snap_to_window_with_margin(px(8.))
            .child(menu)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_skip_lines_and_what_is_disabled() {
        let item = |enabled| Item::Action {
            id: "tab.new",
            enabled,
        };
        let items = [item(true), Item::Line, item(false), item(true)];
        assert_eq!(step(&items, None, true), Some(0));
        assert_eq!(step(&items, Some(0), true), Some(3));
        assert_eq!(step(&items, Some(3), true), Some(0));
        assert_eq!(step(&items, None, false), Some(3));
        assert_eq!(step(&items, Some(3), false), Some(0));
        assert_eq!(step(&[item(false)], None, true), None);
    }
}
