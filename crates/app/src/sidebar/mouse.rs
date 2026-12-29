//! What the mouse does to the sidebar: show, pick, drag, close, change the width.

use super::Sidebar;
use super::rows::place;
use crate::drag::{PULL, drag};
use crate::reorder::Reorder;
use crate::window_frame::content_bounds;
use crate::workspace::{Closing, Named, clamp_sidebar};
use dinorex_ui::{Metrics, Settings, ToolbarPlacement};
use gpui::{
    App, Context, CursorStyle, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Window, canvas, div, point, prelude::*, px,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dragged {
    Tab,
    Session,
}

impl Sidebar {
    pub(super) fn close(&mut self, named: &Named, window: &mut Window, cx: &mut Context<Self>) {
        self.workspace.update(cx, |workspace, cx| match named {
            Named::Tab(session, tab) => {
                let closing = Closing::Tabs(session.clone(), vec![tab.clone()]);
                workspace.ask_close(closing, window, cx);
            }
            Named::Pane(session, pane) => workspace.close_pane(session, pane, window, cx),
            Named::Session(_) => {}
        });
    }

    pub(super) fn press(
        &mut self,
        dragged: Dragged,
        named: Named,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        let several = event.modifiers.control || event.modifiers.shift;
        if let Named::Tab(session, tab) = &named
            && event.click_count == 1
            && !several
        {
            self.workspace
                .update(cx, |workspace, _| workspace.note_click(tab));
            let workspace = self.workspace.read(cx);
            // Several tabs only change places when released, and the list is not in its own
            // order while it is filtered.
            if workspace.is_picked(tab) || !workspace.filter_text(cx).is_empty() {
                return self.workspace.update(cx, |workspace, cx| {
                    let load = workspace.load_tab(session, tab, event.position, cx);
                    drag(cx).update(cx, |drag, cx| drag.press(load, window, cx));
                });
            }
        }
        let sessions = &self.workspace.read(cx).core().read(cx).state().sessions;
        let index = match &named {
            Named::Session(id) => sessions.iter().position(|session| session.id == *id),
            Named::Tab(id, tab) => sessions
                .iter()
                .find(|session| session.id == *id)
                .and_then(|session| session.windows.iter().position(|other| other.id == *tab)),
            Named::Pane(..) => None,
        };
        self.workspace
            .update(cx, |workspace, cx| match (&named, event.click_count) {
                (Named::Session(session), 2) if !several => {
                    // The first click has folded the session.
                    let collapsed = workspace.is_collapsed(session, cx);
                    workspace.set_collapsed(session, !collapsed, cx);
                    workspace.start_rename(named.clone(), window, cx);
                }
                (Named::Tab(session, tab), 2) if !several => {
                    workspace.double_click_tab(session.clone(), tab.clone(), window, cx);
                }
                (Named::Tab(session, tab), _) => {
                    workspace.click_tab(session, tab, event.modifiers, cx);
                }
                (Named::Session(_) | Named::Pane(..), _) => {}
            });
        if let Some(index) = index
            && event.click_count == 1
            && !several
        {
            self.drag = Some((dragged, Reorder::press(named, index, event.position.y)));
        }
    }

    pub(super) fn move_mouse(
        &mut self,
        event: &MouseMoveEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if !event.dragging() {
            // The release went to nobody.
            return self.release_mouse_outside(cx);
        }
        if let Some((width, pressed_at)) = self.resize {
            let right = Settings::get(cx).toolbar_placement == ToolbarPlacement::Right;
            let moved = event.position.x - pressed_at;
            let width = width + if right { -moved } else { moved };
            let width = clamp_sidebar(width, crate::window_frame::content_size(window).width);
            self.workspace
                .update(cx, |workspace, cx| workspace.set_sidebar_width(width, cx));
            return;
        }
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
        self.lift_tab(event, &sizes, gap, window, cx);
    }

    /// A tab pulled out of its session, or out of the sidebar, can go anywhere.
    fn lift_tab(
        &mut self,
        event: &MouseMoveEvent,
        sizes: &[Pixels],
        gap: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some((Dragged::Tab, reorder)) = &self.drag else {
            return;
        };
        if !reorder.started || reorder.from >= sizes.len() {
            return;
        }
        let (all, list) = (content_bounds(window), self.scroll.bounds());
        let is_beside =
            event.position.x < list.left() - PULL || event.position.x > list.right() + PULL;
        let is_out =
            is_beside || reorder.past(sizes, gap).abs() > PULL || !all.contains(&event.position);
        if is_out
            && let Some((_, reorder)) = self.drag.take()
            && let Named::Tab(session, tab) = &reorder.key
        {
            let pressed_at = point(list.left() + PULL * 2., reorder.pressed_at);
            self.workspace.update(cx, |workspace, cx| {
                let load = workspace.load_tab(session, tab, pressed_at, cx);
                drag(cx).update(cx, |drag, cx| drag.lift(load, event.position, window, cx));
            });
        }
    }

    /// The row glides back. False when none was moving.
    pub fn cancel_drag(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        self.drag.take().is_some_and(|(_, drag)| drag.started)
    }

    /// The heights of the things that change places during this drag.
    pub(super) fn drag_sizes(&self, cx: &App) -> Vec<Pixels> {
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
                let groups = self.groups(self.workspace.read(cx).core(), &listed, "", cx);
                let order: Vec<_> = (0..groups.len()).collect();
                let (placed, _) = place(&groups, &order, false, &metrics);
                placed.iter().map(|placed| placed.height).collect()
            }
            None => Vec::new(),
        }
    }

    pub(super) fn drag_gap(&self, cx: &App) -> Pixels {
        let metrics = Metrics::get(cx);
        match &self.drag {
            Some((Dragged::Session, _)) => metrics.sidebar_session_gap,
            _ => metrics.sidebar_row_gap,
        }
    }

    fn release_mouse_outside(&mut self, cx: &mut Context<Self>) {
        self.drag = None;
        self.end_resize(cx);
        cx.notify();
    }

    fn end_resize(&mut self, cx: &mut App) {
        if self.resize.take().is_some() {
            crate::windows::save(cx);
        }
    }

    pub(super) fn release_mouse(&mut self, cx: &mut Context<Self>) {
        self.end_resize(cx);
        let Some((_, drag)) = self.drag.take() else {
            return;
        };
        cx.notify();
        let (named, to) = (drag.key, drag.to);
        self.workspace.update(cx, |workspace, cx| match named {
            // A press on a heading that did not move it.
            Named::Session(session) if !drag.started => {
                let collapsed = workspace.is_collapsed(&session, cx);
                workspace.set_collapsed(&session, !collapsed, cx);
            }
            _ if drag.from == to => {}
            Named::Session(session) => workspace.move_session(&session, to, cx),
            Named::Tab(session, tab) => workspace.move_tab(&session, &tab, to, cx),
            Named::Pane(..) => {}
        });
    }

    /// The edge next to the panes, that changes the width.
    pub(super) fn edge(&self, width: Pixels, cx: &mut Context<Self>) -> impl IntoElement + use<> {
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
    pub(super) fn follow_mouse(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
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
                // The other buttons wait: no menu over a drag.
                window.on_mouse_event(|_: &MouseDownEvent, phase, _, cx| {
                    if phase.capture() {
                        cx.stop_propagation();
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase.bubble() && event.button == MouseButton::Left {
                        up.update(cx, |sidebar, cx| sidebar.release_mouse(cx));
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }
}
