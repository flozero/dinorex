//! The sidebar: every session with its tabs.

mod footer;
mod row_view;
mod rows;

use crate::actions::{Run, shortcut};
use crate::core::Tab;
use crate::reorder::Reorder;
use crate::window_mover::moves_window;
use crate::workspace::{Named, Workspace, clamp_sidebar, matches};
use dinorex_ui::{
    Icon, Metrics, Motion, Settings, ToolbarPlacement, Tooltip, fading_edges, icon_button,
};
use gpui::{
    AnyElement, Context, CursorStyle, Edges, Entity, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, ScrollHandle, SharedString, Window, canvas, div, prelude::*, px,
};
use gpui_base::motion::{spring, transition};
use rex_client::Session;
use row_view::RowState;
use rows::{Group, Placed, place};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Dragged {
    Tab,
    Session,
}

pub struct Sidebar {
    workspace: Entity<Workspace>,
    hovered: Option<SharedString>,
    drag: Option<(Dragged, Reorder<Named>)>,
    /// The width when the edge was pressed, and where the pointer was.
    resize: Option<(Pixels, Pixels)>,
    scroll: ScrollHandle,
}

/// A session and its tabs, as they are drawn.
struct Listed {
    session: Arc<Session>,
    tabs: Vec<Tab>,
}

impl Sidebar {
    pub fn new(workspace: Entity<Workspace>, cx: &mut Context<Self>) -> Self {
        cx.observe(&workspace, |_, _, cx| cx.notify()).detach();
        Self {
            workspace,
            hovered: None,
            drag: None,
            resize: None,
            scroll: ScrollHandle::new(),
        }
    }

    fn listed(&self, cx: &gpui::App) -> Vec<Listed> {
        let core = self.workspace.read(cx).core().read(cx);
        let listed = |session: &Arc<Session>| Listed {
            session: session.clone(),
            tabs: session.windows.iter().map(|tab| core.tab(tab)).collect(),
        };
        core.state().sessions.iter().map(listed).collect()
    }

    fn close(&mut self, named: &Named, cx: &mut Context<Self>) {
        if let Named::Tab(session, tab) = named {
            self.workspace.update(cx, |workspace, cx| {
                workspace.close_tabs(session, std::slice::from_ref(tab), cx)
            });
        }
    }

    fn press(
        &mut self,
        dragged: Dragged,
        named: Named,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        let several = event.modifiers.control || event.modifiers.shift;
        let sessions = &self.workspace.read(cx).core().read(cx).state().sessions;
        let index = match &named {
            Named::Session(id) => sessions.iter().position(|session| session.id == *id),
            Named::Tab(id, tab) => sessions
                .iter()
                .find(|session| session.id == *id)
                .and_then(|session| session.windows.iter().position(|other| other.id == *tab)),
        };
        self.workspace
            .update(cx, |workspace, cx| match (&named, event.click_count) {
                (_, 2) if !several => {
                    // The first click has folded the session.
                    if let Named::Session(session) = &named {
                        let collapsed = workspace.is_collapsed(session);
                        workspace.set_collapsed(session, !collapsed, cx);
                    }
                    workspace.start_rename(named.clone(), window, cx);
                }
                (Named::Tab(session, tab), _) => {
                    workspace.click_tab(session, tab, event.modifiers, cx);
                }
                (Named::Session(_), _) => {}
            });
        if let Some(index) = index
            && event.click_count == 1
            && !several
        {
            self.drag = Some((dragged, Reorder::press(named, index, event.position.y)));
        }
    }

    fn move_mouse(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        if let Some((width, pressed_at)) = self.resize {
            let right = Settings::get(cx).toolbar_placement == ToolbarPlacement::Right;
            let moved = event.position.x - pressed_at;
            let width = width + if right { -moved } else { moved };
            let width = clamp_sidebar(width, crate::window_frame::content_size(window).width);
            self.workspace
                .update(cx, |workspace, cx| workspace.set_sidebar_width(width, cx));
            return;
        }
        // The list is not in its own order while it is filtered.
        if !self.workspace.read(cx).filter_text(cx).is_empty() {
            return;
        }
        let sizes = self.drag_sizes(cx);
        let gap = self.drag_gap(cx);
        if let Some((_, drag)) = &mut self.drag
            && drag.from < sizes.len()
        {
            drag.follow(event.position.y, &sizes, gap);
            cx.notify();
        }
    }

    /// The heights of the things that change places during this drag.
    fn drag_sizes(&self, cx: &gpui::App) -> Vec<Pixels> {
        let metrics = Metrics::get(cx);
        let listed = self.listed(cx);
        match &self.drag {
            Some((
                Dragged::Tab,
                Reorder {
                    key: Named::Tab(id, _),
                    ..
                },
            )) => {
                let session = listed.iter().find(|listed| listed.session.id == *id);
                let count = session.map_or(0, |listed| listed.tabs.len());
                vec![metrics.sidebar_row_height; count]
            }
            Some(_) => {
                let groups = self.groups(&listed, "", cx);
                let order: Vec<_> = (0..groups.len()).collect();
                let (placed, _) = place(&groups, &order, false, &metrics);
                placed.iter().map(|placed| placed.height).collect()
            }
            None => Vec::new(),
        }
    }

    fn drag_gap(&self, cx: &gpui::App) -> Pixels {
        let metrics = Metrics::get(cx);
        match &self.drag {
            Some((Dragged::Session, _)) => metrics.sidebar_session_gap,
            _ => metrics.sidebar_row_gap,
        }
    }

    fn release_mouse(&mut self, cx: &mut Context<Self>) {
        if self.resize.take().is_some() {
            self.workspace
                .update(cx, |workspace, cx| workspace.remember(cx));
        }
        let Some((_, drag)) = self.drag.take() else {
            return;
        };
        cx.notify();
        let (named, to) = (drag.key, drag.to);
        self.workspace.update(cx, |workspace, cx| match named {
            // A press on a heading that did not move it.
            Named::Session(session) if !drag.started => {
                let collapsed = workspace.is_collapsed(&session);
                workspace.set_collapsed(&session, !collapsed, cx);
            }
            _ if drag.from == to => {}
            Named::Session(session) => workspace.move_session(&session, to, cx),
            Named::Tab(session, tab) => workspace.move_tab(&session, &tab, to, cx),
        });
    }

    fn groups(&self, listed: &[Listed], filter: &str, cx: &gpui::App) -> Vec<Group> {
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

    fn header(&self, connected: bool) -> impl IntoElement + use<> {
        let run = |id: &'static str| {
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut gpui::App| {
                window.dispatch_action(Box::new(Run(id)), cx)
            }
        };
        div()
            .flex()
            .size_full()
            .justify_between()
            .child(
                icon_button("fold", Icon::Sidebar)
                    .sidebar()
                    .tooltip(
                        Tooltip::new("Toggle Sidebar").shortcut(shortcut("view.toggle_sidebar")),
                    )
                    .on_click(run("view.toggle_sidebar")),
            )
            .child(
                div()
                    .flex()
                    .gap(px(2.))
                    .child(
                        icon_button("activity", Icon::Activity)
                            .sidebar()
                            .disabled(true)
                            .tooltip(Tooltip::new("Activity")),
                    )
                    .child(
                        icon_button("palette", Icon::Command)
                            .sidebar()
                            .disabled(true)
                            .tooltip(Tooltip::new("Command Palette")),
                    )
                    .child(
                        icon_button("new-tab", Icon::Plus)
                            .sidebar()
                            .disabled(!connected)
                            .tooltip(Tooltip::new("New Tab").shortcut(shortcut("tab.new")))
                            .on_click(run("tab.new")),
                    ),
            )
    }

    /// Every row at its place, and the height of all of them.
    fn list(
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

        let mut views = Vec::new();
        let mut on_top = Vec::new();
        for (index, (listed, mut placed)) in listed.iter().zip(placed).enumerate() {
            let mut lifted = false;
            match &drag {
                Some((Dragged::Session, drag)) if drag.from == index => {
                    let shift = drag.position(&sizes, gap) - placed.heading;
                    placed.heading += shift;
                    placed.tabs.iter_mut().for_each(|tab| *tab += shift);
                    lifted = true;
                }
                Some((Dragged::Tab, drag))
                    if matches!(&drag.key, Named::Tab(id, _) if *id == listed.session.id)
                        && drag.from < listed.tabs.len() =>
                {
                    let first =
                        placed.heading + metrics.sidebar_heading_height + metrics.sidebar_row_gap;
                    let step = metrics.sidebar_row_height + metrics.sidebar_row_gap;
                    for (place, &tab) in drag.order(listed.tabs.len()).iter().enumerate() {
                        placed.tabs[tab] = first + step * place as f32;
                    }
                    placed.tabs[drag.from] = first + drag.position(&sizes, gap);
                }
                _ => {}
            }
            let dragged_tab = match &drag {
                Some((Dragged::Tab, drag)) => Some(&drag.key),
                _ => None,
            };
            let group = self.group(listed, &placed, lifted, dragged_tab, width, window, cx);
            for (over, view) in group {
                match over || lifted {
                    true => on_top.push(view),
                    false => views.push(view),
                }
            }
        }
        views.extend(on_top);
        (views, height)
    }

    /// The heading and the tabs of one session. True for what the mouse holds.
    #[allow(clippy::too_many_arguments)]
    fn group(
        &self,
        listed: &Listed,
        placed: &Placed,
        lifted: bool,
        dragged_tab: Option<&Named>,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<(bool, AnyElement)> {
        let metrics = Metrics::get(cx);
        let session = &listed.session;
        let workspace = self.workspace.read(cx);
        let collapsed = workspace.is_collapsed(&session.id);
        let on_screen = workspace.session_id() == Some(&session.id);
        let row_width = width - metrics.sidebar_inset * 2.;

        let mut views = Vec::with_capacity(listed.tabs.len() + 1);
        for ((tab, y), visible) in listed.tabs.iter().zip(&placed.tabs).zip(&placed.visible) {
            let held = matches!(dragged_tab, Some(Named::Tab(_, id)) if *id == tab.id);
            let dragging = self.drag.as_ref().is_some_and(|(_, drag)| drag.started);
            let state = RowState {
                selected: on_screen && session.active_window.as_ref() == Some(&tab.id),
                picked: self.workspace.read(cx).is_picked(&tab.id),
                hovered: !dragging && self.hovered.as_ref() == Some(&tab.key),
                width: row_width,
            };
            let row = |this: &Self, window: &mut Window, cx: &mut Context<Self>| {
                this.tab_row(&session.id, tab, state, window, cx)
            };
            let size = metrics.sidebar_row_height;
            let slot = Slot {
                key: &tab.key,
                y: *y,
                height: size,
                width: row_width,
                visible: *visible,
                held: held || lifted,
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
            held: lifted,
        };
        views.extend(
            self.slot(slot, heading, window, cx)
                .map(|view| (false, view)),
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

    /// The edge next to the panes, that changes the width.
    fn edge(&self, width: Pixels, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        const ZONE: Pixels = px(8.);
        let right = Settings::get(cx).toolbar_placement == ToolbarPlacement::Right;
        div()
            .id("sidebar-edge")
            .absolute()
            .top_0()
            .bottom_0()
            .w(ZONE)
            .map(|edge| match right {
                true => edge.left(-ZONE / 2.),
                false => edge.right(-ZONE / 2.),
            })
            .cursor(CursorStyle::ResizeLeftRight)
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.resize = Some((width, event.position.x));
                    cx.notify();
                }),
            )
    }

    /// A drag goes on when the pointer leaves the sidebar.
    fn follow_mouse(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let sidebar = cx.entity();
        let held = self.drag.is_some() || self.resize.is_some();
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                if !held {
                    return;
                }
                let up = sidebar.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase.bubble() {
                        sidebar.update(cx, |sidebar, cx| sidebar.move_mouse(event, window, cx));
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.bubble() {
                        up.update(cx, |sidebar, cx| sidebar.release_mouse(cx));
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }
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

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        const FADE: Pixels = px(18.);
        let metrics = Metrics::get(cx);
        let width = Settings::get(cx).sidebar_width;
        let workspace = self.workspace.clone();
        let connected = workspace.read(cx).is_connected(cx);
        let (rows, height) = self.list(width, window, cx);

        // The fades grow with what is hidden above and below.
        let hidden_above = -self.scroll.offset().y;
        let hidden_below = self.scroll.max_offset().y - hidden_above;
        let fade = Edges {
            top: hidden_above.clamp(px(0.), FADE),
            bottom: hidden_below.clamp(px(0.), FADE),
            ..Default::default()
        };
        let list = div()
            .id("sidebar-list")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(
                div()
                    .relative()
                    .h(height + px(4.))
                    .mt(metrics.sidebar_list_top - metrics.sidebar_header)
                    .children(rows),
            );
        let buttons_y = (metrics.sidebar_header + px(8.) - metrics.sidebar_button) / 2.;
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .child(
                moves_window("sidebar-header", window, cx)
                    .flex_none()
                    .h(metrics.sidebar_header)
                    .pt(buttons_y)
                    .px(metrics.sidebar_inset)
                    .child(self.header(connected)),
            )
            .child(div().flex_1().min_h_0().child(fading_edges(list, fade)))
            .child(footer::footer(&workspace, width, window, cx))
            .child(self.edge(width, cx))
            .child(self.follow_mouse(cx))
    }
}
