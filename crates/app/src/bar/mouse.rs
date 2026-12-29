//! What the mouse does to the tabs of the bar: show, pick, drag, close, scroll.

use super::TabBar;
use super::layout::{GAP, INSET};
use crate::drag::{PULL, Zone, drag, edge_push, spot};
use crate::reorder::Reorder;
use crate::window_frame::content_bounds;
use crate::workspace::Closing;
use crate::workspace::Named;
use gpui::{
    Bounds, Context, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    ScrollEvent, SharedString, Size, Window, canvas, point, prelude::*,
};

impl TabBar {
    pub(super) fn hover(&mut self, key: &SharedString, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
            self.hovered = Some(key.clone());
        } else if self.hovered.as_ref() == Some(key) {
            self.hovered = None;
        }
        let tab = self.shown.tabs.iter().find(|tab| tab.key == *key);
        let about = tab.zip(self.shown.session.clone());
        let about = about.map(|(tab, session)| Named::Tab(session, tab.id.clone()));
        self.workspace.update(cx, |workspace, cx| match about {
            Some(about) if hovered => workspace.hover_about(about, cx),
            _ => workspace.leave_card(cx),
        });
        cx.notify();
    }

    pub(super) fn press(
        &mut self,
        index: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(session), Some(tab)) = (self.shown.session.clone(), self.shown.tabs.get(index))
        else {
            return;
        };
        let (id, key) = (tab.id.clone(), tab.key.clone());
        let several = event.modifiers.control || event.modifiers.shift;
        if event.click_count == 1 {
            self.workspace
                .update(cx, |workspace, _| workspace.note_click(&id));
        }
        let is_picked = self.workspace.read(cx).is_picked(&id);
        if is_picked && !several && event.click_count == 1 {
            // The picked tabs are carried together. They only change places when released.
            return self.workspace.update(cx, |workspace, cx| {
                let load = workspace.load_tab(&session, &id, event.position, cx);
                drag(cx).update(cx, |drag, cx| drag.press(load, window, cx));
            });
        }
        self.workspace
            .update(cx, |workspace, cx| match event.click_count {
                2 if !several => workspace.double_click_tab(session, id, window, cx),
                _ => workspace.click_tab(&session, &id, event.modifiers, cx),
            });
        if !several && event.click_count == 1 {
            self.drag = Some(Reorder::press(key, index, event.position.x));
        }
    }

    /// The tab changes places in its row. Pulled out of the row, it is lifted.
    fn drag_to(
        &mut self,
        event: &MouseMoveEvent,
        row: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(reorder), Some(layout)) = (&mut self.drag, self.shown.layout) else {
            return;
        };
        cx.notify();
        if !event.dragging() || reorder.from >= layout.count {
            self.drag = None;
            return;
        }
        reorder.follow(event.position.x, &vec![layout.tab; layout.count], GAP);
        let (top, bottom) = (row.top() - PULL, row.bottom() + PULL);
        let is_out = event.position.y < top
            || event.position.y > bottom
            || !content_bounds(window).contains(&event.position);
        if is_out && let Some(reorder) = self.drag.take() {
            let tab = self.shown.tabs.iter().find(|tab| tab.key == reorder.key);
            let (Some(session), Some(tab)) = (&self.shown.session, tab) else {
                return;
            };
            let pressed_at = point(reorder.pressed_at, row.center().y);
            self.workspace.update(cx, |workspace, cx| {
                let load = workspace.load_tab(session, &tab.id, pressed_at, cx);
                drag(cx).update(cx, |drag, cx| drag.lift(load, event.position, window, cx));
            });
        }
    }

    /// The tab glides back. False when none was moving.
    pub fn cancel_drag(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        self.drag.take().is_some_and(|drag| drag.started)
    }

    pub(super) fn drop_tab(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        cx.notify();
        let tab = self.shown.tabs.iter().find(|tab| tab.key == drag.key);
        if let (Some(session), Some(tab)) = (self.shown.session.clone(), tab)
            && drag.to != drag.from
        {
            let id = tab.id.clone();
            self.workspace.update(cx, |workspace, cx| {
                workspace.move_tab(&session, &id, drag.to, cx)
            });
        }
    }

    /// The tabs keep their width, so that the next cross comes under the pointer.
    pub(super) fn close_with_mouse(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(session), Some(tab)) = (self.shown.session.clone(), self.shown.tabs.get(index))
        else {
            return;
        };
        let is_last = index + 1 == self.shown.tabs.len();
        self.frozen = match is_last {
            true => None,
            false => self.shown.layout.map(|layout| layout.tab),
        };
        let closing = Closing::Tabs(session, vec![tab.id.clone()]);
        self.workspace
            .update(cx, |workspace, cx| workspace.ask_close(closing, window, cx));
    }

    pub(super) fn scroll_by(
        &mut self,
        event: &ScrollEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(layout) = self.shown.layout else {
            return;
        };
        let delta = event.delta.pixel_delta(window.line_height());
        let delta = if delta.x.abs() > delta.y.abs() {
            delta.x
        } else {
            delta.y
        };
        self.scroll = layout.clamp_scroll(self.scroll - delta);
        cx.notify();
    }

    /// The drag goes on when the pointer leaves the bar.
    pub(super) fn follow_mouse(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let bar = cx.entity();
        let dragging = self.drag.is_some();
        canvas(
            |_, _, _| (),
            move |row, (), window, _| {
                if !dragging {
                    return;
                }
                let up = bar.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase.bubble() {
                        bar.update(cx, |bar, cx| bar.drag_to(event, row, window, cx));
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
                        up.update(cx, |bar, cx| bar.drop_tab(cx));
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }
}

impl Zone for TabBar {
    fn aim(&mut self, at: Point<Pixels>, _: Size<Pixels>, cx: &mut Context<Self>) {
        let (Some(layout), Some(session)) = (self.shown.layout, &self.shown.session) else {
            return;
        };
        let x = at.x - self.tabs_x;
        // After the tabs, the rest of the bar is their end.
        let x = match x > layout.track {
            true => Pixels::MAX,
            false => x + self.scroll,
        };
        let spot = spot(x, layout.tab + GAP, layout.count);
        let tabs: Vec<_> = self.shown.tabs.iter().map(|tab| tab.id.clone()).collect();
        self.workspace.update(cx, |workspace, cx| {
            workspace.aim_at_tabs(session, &tabs, spot, cx)
        });
    }

    fn scroll_near(&mut self, at: Point<Pixels>, _: Size<Pixels>) -> bool {
        let Some(layout) = self.shown.layout else {
            return false;
        };
        let push = edge_push(at.x - self.tabs_x, layout.track - INSET * 2.);
        let before = self.scroll;
        self.scroll = layout.clamp_scroll(before + push);
        self.scroll != before
    }
}
