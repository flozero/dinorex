//! What the mouse does to the tabs of the bar: show, pick, drag, close, scroll.

use super::TabBar;
use super::layout::GAP;
use crate::reorder::Reorder;
use crate::workspace::{Closing, Named};
use gpui::{
    Context, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ScrollEvent, SharedString, Window,
    canvas, prelude::*,
};

impl TabBar {
    pub(super) fn hover(&mut self, key: &SharedString, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
            self.hovered = Some(key.clone());
        } else if self.hovered.as_ref() == Some(key) {
            self.hovered = None;
        }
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
        self.workspace
            .update(cx, |workspace, cx| match event.click_count {
                2 if !several => workspace.start_rename(Named::Tab(session, id), window, cx),
                _ => workspace.click_tab(&session, &id, event.modifiers, cx),
            });
        if !several && event.click_count == 1 {
            self.drag = Some(Reorder::press(key, index, event.position.x));
        }
    }

    pub(super) fn drag_to(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let (Some(drag), Some(layout)) = (&mut self.drag, self.shown.layout) else {
            return;
        };
        if !event.dragging() || drag.from >= layout.count {
            self.drag = None;
        } else {
            drag.follow(event.position.x, &vec![layout.tab; layout.count], GAP);
        }
        cx.notify();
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
            move |_, (), window, _| {
                if !dragging {
                    return;
                }
                let up = bar.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.bubble() {
                        bar.update(cx, |bar, cx| bar.drag_to(event, cx));
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.bubble() {
                        up.update(cx, |bar, cx| bar.drop_tab(cx));
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }
}
