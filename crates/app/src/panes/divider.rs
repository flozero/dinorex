//! The handles between the panes.

use super::PaneArea;
use super::places::{Divider, position};
use dinorex_ui::{Metrics, Theme};
use gpui::{
    AnyElement, App, Context, CursorStyle, Hitbox, HitboxBehavior, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, canvas, div, prelude::*, px,
};
use rex_client::Direction;

pub struct Drag {
    divider: Divider,
    /// From the start of the gap to the pointer, in the window.
    offset: Pixels,
}

impl PaneArea {
    pub(super) fn handle(&self, divider: &Divider, cx: &mut Context<Self>) -> AnyElement {
        let metrics = Metrics::get(cx);
        let (gap, width) = (divider.gap, metrics.divider_handle);
        let across = divider.direction == Direction::Horizontal;
        let handle = div().id(gpui::SharedString::from(divider.split.to_string()));
        let handle = match across {
            true => handle.left(gap.center().x - width / 2.).top(gap.top()),
            false => handle.left(gap.left()).top(gap.center().y - width / 2.),
        };
        let handle = match across {
            true => handle.w(width).h(gap.size.height),
            false => handle.w(gap.size.width).h(width),
        };
        // Without a gap, only a line tells the panes apart.
        let line = (metrics.pane_gap == px(0.)).then(|| {
            let line = div()
                .absolute()
                .bg(Theme::get(cx).palette.content.opacity(0.08));
            match across {
                true => line.left(width / 2.).w(px(1.)).h_full(),
                false => line.top(width / 2.).h(px(1.)).w_full(),
            }
        });
        let divider = divider.clone();
        handle
            .absolute()
            .occlude()
            .cursor(cursor(divider.direction))
            .children(line)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if event.click_count == 2 {
                        this.even(&divider, cx);
                        return;
                    }
                    let start = position(divider.gap.origin, divider.direction);
                    this.drag = Some(Drag {
                        offset: position(event.position, divider.direction) - start,
                        divider: divider.clone(),
                    });
                    cx.notify();
                }),
            )
            .into_any_element()
    }

    fn drag_to(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(drag) = &self.drag else { return };
        let pointer = position(event.position, drag.divider.direction);
        let ratio = drag.divider.ratio_at(pointer - drag.offset);
        let split = drag.divider.split.clone();
        self.workspace
            .update(cx, |workspace, cx| workspace.set_ratio(&split, ratio, cx));
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        self.drag = None;
        cx.notify();
    }

    fn even(&mut self, divider: &Divider, cx: &mut Context<Self>) {
        self.workspace
            .update(cx, |workspace, cx| workspace.even_split(&divider.split, cx));
    }

    /// A drag goes on when the pointer leaves the handle.
    pub(super) fn follow_drag(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let cursor = cursor(self.drag.as_ref()?.divider.direction);
        let area = cx.entity();
        let paint = move |_, _: Hitbox, window: &mut gpui::Window, _: &mut App| {
            window.set_window_cursor_style(cursor);
            let up = area.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase.bubble() {
                    area.update(cx, |area, cx| match event.pressed_button {
                        Some(_) => area.drag_to(event, cx),
                        // The release can come before this drawing, and then nobody saw it.
                        None => area.end_drag(cx),
                    });
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase.bubble() && event.button == MouseButton::Left {
                    up.update(cx, |area, cx| area.end_drag(cx));
                }
            });
        };
        // The panes must not see the pointer pass.
        let cover = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::BlockMouse),
            paint,
        );
        Some(cover.absolute().size_full())
    }
}

fn cursor(direction: Direction) -> CursorStyle {
    match direction {
        Direction::Horizontal => CursorStyle::ResizeColumn,
        Direction::Vertical => CursorStyle::ResizeRow,
    }
}
