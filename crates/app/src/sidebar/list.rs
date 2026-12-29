//! The rows of the sidebar at their places, with everything that moves them.

use super::Sidebar;
use super::mouse::Dragged;
use super::row_view::RowState;
use super::rows::{Group, Held, Placed, place, reveal};
use crate::core::Tab;
use crate::drag::{LIFTED_OPACITY, drag};
use crate::window_frame::content_size;
use crate::workspace::matches;
use dinorex_ui::{Metrics, Motion, Settings};
use gpui::{AnyElement, App, Context, Pixels, SharedString, Window, div, point, prelude::*, px};
use gpui_base::motion::{spring, transition};
use rex_client::Session;
use std::sync::Arc;

/// A session and its tabs, as they are drawn.
pub struct Listed {
    pub session: Arc<Session>,
    pub tabs: Vec<Tab>,
}

struct Slot<'a> {
    key: &'a SharedString,
    y: Pixels,
    height: Pixels,
    width: Pixels,
    visible: bool,
    /// Under the pointer: it follows at once.
    held: bool,
}

impl Sidebar {
    pub(super) fn listed(&self, cx: &App) -> Vec<Listed> {
        let core = self.workspace.read(cx).core().read(cx);
        let listed = |session: &Arc<Session>| Listed {
            session: session.clone(),
            tabs: session.windows.iter().map(|tab| core.tab(tab)).collect(),
        };
        core.state().sessions.iter().map(listed).collect()
    }

    pub(super) fn groups(&self, listed: &[Listed], filter: &str, cx: &App) -> Vec<Group> {
        let workspace = self.workspace.read(cx);
        let group = |listed: &Listed| {
            let name = &listed.session.label;
            let tabs: Vec<bool> = listed
                .tabs
                .iter()
                .map(|tab| matches(&tab.title.plain(), name, filter))
                .collect();
            Group {
                collapsed: workspace.is_collapsed(&listed.session.id),
                shown: filter.is_empty() || tabs.contains(&true),
                tabs,
            }
        };
        listed.iter().map(group).collect()
    }

    /// Every row at its place, and the height of all of them.
    pub(super) fn list(
        &mut self,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Vec<AnyElement>, Pixels) {
        let metrics = Metrics::get(cx);
        let listed = self.listed(cx);
        let filter = self.workspace.read(cx).filter_text(cx);
        let groups = self.groups(&listed, &filter, cx);

        let drag = self.drag.clone().filter(|(_, drag)| drag.started);
        let (sizes, gap) = (self.drag_sizes(cx), self.drag_gap(cx));
        let order = match &drag {
            Some((Dragged::Session, drag)) => drag.order(groups.len()),
            _ => (0..groups.len()).collect(),
        };
        let (placed, height) = place(&groups, &order, !filter.is_empty(), &metrics);

        self.reveal_selected(&listed, &placed, window, cx);

        let mut views = Vec::new();
        let mut on_top = Vec::new();
        let marked = placed.clone();
        for (index, (listed, mut placed)) in listed.iter().zip(placed).enumerate() {
            match &drag {
                Some((Dragged::Session, drag)) if drag.from == index => {
                    placed.move_to(drag.position(&sizes, gap));
                    placed.held = Held::All;
                }
                Some((Dragged::Tab, drag))
                    if drag.key.session() == &listed.session.id
                        && drag.from < listed.tabs.len() =>
                {
                    let order = drag.order(listed.tabs.len());
                    placed.reorder(&order, &metrics);
                    placed.tabs[drag.from] =
                        placed.first_tab(&metrics) + drag.position(&sizes, gap);
                    placed.held = Held::Tab(drag.from);
                }
                _ => {}
            }
            for (held, view) in self.group(listed, &placed, width, window, cx) {
                match held {
                    true => on_top.push(view),
                    false => views.push(view),
                }
            }
        }
        views.extend(on_top);
        views.extend(self.drop_mark(&listed, &marked, width, window, cx));
        (views, height)
    }

    /// Scrolls to the selected tab when it is another one than before, or when the window has
    /// another height.
    fn reveal_selected(
        &mut self,
        listed: &[Listed],
        placed: &[Placed],
        window: &Window,
        cx: &Context<Self>,
    ) {
        let selected = self.workspace.read(cx).tab_id();
        let row = listed.iter().zip(placed).find_map(|(listed, placed)| {
            let mut tabs = listed.tabs.iter();
            let index = tabs.position(|tab| Some(&tab.id) == selected)?;
            Some((&listed.tabs[index].key, placed.tabs[index]))
        });
        let Some((key, y)) = row else {
            return;
        };
        let metrics = Metrics::get(cx);
        let list = content_size(window).height - metrics.sidebar_header - metrics.sidebar_footer;
        let revealed = Some((key.clone(), list));
        if self.revealed == revealed {
            return;
        }
        self.revealed = revealed;
        let top = y + metrics.sidebar_list_top - metrics.sidebar_header;
        let row = top..top + metrics.sidebar_row_height;
        let scrolled = reveal(row, list, -self.scroll.offset().y);
        self.scroll.set_offset(point(px(0.), -scrolled));
    }

    /// The heading and the tabs of one session. True for what the mouse holds.
    fn group(
        &self,
        listed: &Listed,
        placed: &Placed,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<(bool, AnyElement)> {
        let metrics = Metrics::get(cx);
        let session = &listed.session;
        let workspace = self.workspace.read(cx);
        let collapsed = workspace.is_collapsed(&session.id);
        let on_screen = workspace.session_id() == Some(&session.id);
        let shortcuts = workspace.tab_keys(cx);
        let row_width = width - metrics.sidebar_inset * 2.;
        let dragging = self.drag.as_ref().is_some_and(|(_, drag)| drag.started);
        let all_held = placed.held == Held::All;

        let carried = drag(cx).read(cx).carried().cloned();
        let mut views = Vec::with_capacity(listed.tabs.len() + 1);
        for (index, tab) in listed.tabs.iter().enumerate() {
            let held = all_held || placed.held == Held::Tab(index);
            let state = RowState {
                selected: on_screen && self.workspace.read(cx).tab_id() == Some(&tab.id),
                picked: self.workspace.read(cx).is_picked(&tab.id),
                hovered: !dragging && self.hovered.as_ref() == Some(&tab.key),
                width: row_width,
                shortcut: shortcuts.get(&tab.id).cloned(),
            };
            let is_lifted = carried
                .as_ref()
                .is_some_and(|carried| carried.has_tab(&tab.id));
            let is_faded = is_lifted || self.workspace.read(cx).is_elsewhere(&tab.id, cx);
            let row = |this: &Self, window: &mut Window, cx: &mut Context<Self>| {
                let row = this.tab_row(&session.id, tab, state, window, cx);
                let row = div().size_full().child(row);
                let row = row.when(is_faded, |row| row.opacity(LIFTED_OPACITY));
                row.into_any_element()
            };
            let slot = Slot {
                key: &tab.key,
                y: placed.tabs[index],
                height: metrics.sidebar_row_height,
                width: row_width,
                visible: placed.visible[index],
                held,
            };
            views.extend(self.slot(slot, row, window, cx).map(|view| (held, view)));
        }
        let key: SharedString = session.id.to_string().into();
        let hovered = self.hovered.as_ref() == Some(&key);
        let heading = |this: &Self, window: &mut Window, cx: &mut Context<Self>| {
            this.heading(session, collapsed, hovered, window, cx)
        };
        let slot = Slot {
            key: &key,
            y: placed.heading,
            height: metrics.sidebar_heading_height,
            width: row_width,
            visible: placed.shown,
            held: all_held,
        };
        views.extend(
            self.slot(slot, heading, window, cx)
                .map(|view| (all_held, view)),
        );
        views
    }

    /// Puts a row at its place. It glides there, and a hidden one fades out.
    fn slot(
        &self,
        slot: Slot,
        row: impl FnOnce(&Self, &mut Window, &mut Context<Self>) -> AnyElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let style = Settings::get(cx).animation;
        let policy = match slot.held {
            true => Motion::sidebar_rows(style).with_travel(false),
            false => Motion::sidebar_rows(style),
        };
        let y = spring(format!("{}-y", slot.key), slot.y, policy, window, cx);
        let shown = if slot.visible { 1. } else { 0. };
        let fade = Motion::Hover.transition(style);
        let shown = transition(format!("{}-shown", slot.key), shown, fade, window, cx);
        if shown <= 0. {
            return None;
        }
        let row = row(self, window, cx);
        let row = div()
            .absolute()
            .top(y)
            .left(Metrics::get(cx).sidebar_inset)
            .w(slot.width)
            .h(slot.height)
            .opacity(shown)
            .child(row);
        Some(row.into_any_element())
    }
}
