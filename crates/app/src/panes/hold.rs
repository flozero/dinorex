//! What the mouse holds among the panes: a divider, a floating window or the capsules. Panes that
//! can go elsewhere are carried by `drag` instead.

use super::PaneArea;
use super::capsules::CapsuleDrag;
use super::divider::Drag;
use super::floating::FloatDrag;
use gpui::{
    App, Context, CursorStyle, Hitbox, HitboxBehavior, MouseButton, MouseMoveEvent, MouseUpEvent,
    canvas, prelude::*,
};

pub enum Hold {
    Divider(Drag),
    Float(FloatDrag),
    Capsules(CapsuleDrag),
}

impl Hold {
    fn cursor(&self) -> CursorStyle {
        match self {
            Self::Divider(drag) => drag.cursor(),
            Self::Float(drag) => drag.cursor(),
            Self::Capsules(_) => CursorStyle::ClosedHand,
        }
    }
}

impl PaneArea {
    fn drag_to(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let at = event.position;
        match &mut self.hold {
            Some(Hold::Divider(_)) => self.drag_divider(at, cx),
            Some(Hold::Float(_)) => self.drag_float(at, cx),
            Some(Hold::Capsules(drag)) => drag.move_to(at),
            None => return,
        }
        cx.notify();
    }

    /// Puts back the floating window or the capsules that the mouse holds. A divider stays where it
    /// is.
    pub fn cancel_hold(&mut self, cx: &mut Context<Self>) -> bool {
        let hold = self.hold.take();
        if let Some(Hold::Float(drag)) = &hold {
            drag.put_back(self, cx);
        }
        self.put_back_afloat(cx);
        cx.notify();
        hold.is_some()
    }

    fn end_hold(&mut self, cx: &mut Context<Self>) {
        if let Some(Hold::Capsules(drag)) = self.hold.take() {
            self.drop_capsules(drag, cx);
        }
        cx.notify();
    }

    /// A drag goes on when the pointer leaves what it holds.
    pub(super) fn follow_hold(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let cursor = self.hold.as_ref()?.cursor();
        let area = cx.entity();
        let paint = move |_, _: Hitbox, window: &mut gpui::Window, _: &mut App| {
            window.set_window_cursor_style(cursor);
            let up = area.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase.bubble() {
                    area.update(cx, |area, cx| match event.pressed_button {
                        Some(_) => area.drag_to(event, cx),
                        // The release can come before this drawing, and then nobody saw it.
                        None => area.end_hold(cx),
                    });
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase.bubble() && event.button == MouseButton::Left {
                    up.update(cx, |area, cx| area.end_hold(cx));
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
