//! The mouse and the wheel.

use std::time::Instant;

use dinorex_term::{MouseReports, ScrollTo};
use dinorex_ui::Settings;
use gpui::{
    Bounds, Context, DispatchPhase, Entity, Hitbox, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollDelta, ScrollEvent, TouchPhase, Window,
};

use crate::actions::*;
use crate::keys::mods;
use crate::links::Pointed;
use crate::scroll;
use crate::view::{TerminalEvent, TerminalView};

#[derive(Default)]
pub struct Mouse {
    /// Where the view was in the last drawing.
    pub pane: Bounds<Pixels>,
    pub hitbox: Option<Hitbox>,
    /// Steps of the wheel for the size of the text, not used yet.
    font_steps: f32,
    /// The left button is down since a press here.
    held: bool,
    /// A part of a row that was scrolled, when only whole rows move.
    part_of_row: f32,
}

/// Listens to the whole window: a drag can go out of the view.
pub fn listen(view: &Entity<TerminalView>, hitbox: Hitbox, window: &mut Window) {
    window.on_mouse_event({
        let (view, hitbox) = (view.clone(), hitbox.clone());
        move |event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && hitbox.is_hovered(window) {
                view.update(cx, |view, cx| view.mouse_down(event, window, cx));
            }
        }
    });
    window.on_mouse_event({
        let (view, hitbox) = (view.clone(), hitbox.clone());
        move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble {
                let inside = hitbox.is_hovered(window);
                view.update(cx, |view, cx| {
                    // Every pane of the tab comes back from another device, not only this one.
                    if inside || window.is_window_active() {
                        view.claim_if_lost(cx);
                    }
                    view.mouse_move(event, inside, cx);
                });
            }
        }
    });
    window.on_mouse_event({
        let view = view.clone();
        move |event: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble {
                view.update(cx, |view, cx| view.mouse_up(event, cx));
            }
        }
    });
    window.on_mouse_event({
        let view = view.clone();
        move |event: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && hitbox.should_handle_scroll(window) {
                cx.stop_propagation();
                view.update(cx, |view, cx| view.wheel(event, window, cx));
            }
        }
    });
}

impl TerminalView {
    pub(crate) fn program_has_mouse(&self) -> bool {
        self.frame.modes.mouse != MouseReports::None
    }

    /// The program has the wheel: it knows the mouse, or takes arrows for it.
    fn program_has_wheel(&self) -> bool {
        self.program_has_mouse() || self.frame.modes.wheel_is_arrows
    }

    /// Whether the wheel is for the program now: the pointer is over the view, with nothing above.
    pub fn sends_wheel(&self, window: &Window) -> bool {
        let hitbox = self.mouse.hitbox.as_ref();
        self.program_has_wheel() && hitbox.is_some_and(|hitbox| hitbox.should_handle_scroll(window))
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(button) = server_button(event.button) else {
            return;
        };
        if self.question.is_some() {
            return;
        }
        let had_focus = self.focus.is_focused(window);
        if !had_focus {
            self.focus(window, cx);
            cx.emit(TerminalEvent::Focused);
        }
        self.claim_if_lost(cx);
        self.glide.stop();
        if event.button == MouseButton::Left {
            self.mouse.held = true;
            if self.hold_scrollbar(event.position, cx) || self.links.press() {
                return;
            }
            self.press_to_drag(event.position, cx);
            // The click that gives the focus does nothing else. With Ctrl, a click is for links
            // and a drag is for the whole pane.
            let is_for_program = self.program_has_mouse();
            if !had_focus || (event.modifiers.control && !is_for_program) {
                return;
            }
        }
        let Some(at) = self.position(event.position) else {
            return;
        };
        if self.terminal.mouse_down(button, at, mods(event.modifiers)) {
            return;
        }
        match event.button {
            MouseButton::Middle => {
                self.leave_copy_mode(window, cx);
                self.paste_primary(cx);
            }
            MouseButton::Right => self.open_menu(event.position, cx),
            _ => {}
        }
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, inside: bool, cx: &mut Context<Self>) {
        if let Some(from_top) = self.scrollbar.held {
            return self.drag_scrollbar(event.position.y - from_top, cx);
        }
        // The release says if it was a click on the link.
        if self.links.is_pressed() {
            return;
        }
        if self.drag_out(event, cx) {
            return;
        }
        let Some(at) = self.position(event.position) else {
            return;
        };
        let link_key = inside && event.pressed_button.is_none() && event.modifiers.control;
        self.point_at_link(link_key.then_some(at), cx);
        // A drag that began somewhere else is not for this terminal.
        if self.terminal.holds_button() || inside && event.pressed_button.is_none() {
            self.terminal.mouse_move(at, mods(event.modifiers));
        }
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        self.drag_out = None;
        self.mouse.held &= event.button != MouseButton::Left;
        if self.scrollbar.held.take().is_some() {
            return self.show_scrollbar(cx);
        }
        let (Some(button), Some(at)) = (server_button(event.button), self.position(event.position))
        else {
            return;
        };
        if event.button == MouseButton::Left && self.links.is_pressed() {
            return self.release_link(at, event.modifiers.shift, cx);
        }
        if self.terminal.mouse_up(button, at, mods(event.modifiers)) {
            self.copy_selected(cx);
        }
    }

    /// Whether the left button is still down after a press here.
    pub fn is_held(&self) -> bool {
        self.mouse.held
    }

    /// Forgets the buttons that are down. For a view that will not see their release: it is
    /// hidden, or the drag is about something else now.
    pub fn let_go(&mut self) {
        self.scrollbar.held = None;
        self.links.forget();
        self.drag_out = None;
        self.terminal.let_go();
    }

    pub(crate) fn position(&self, pointer: Point<Pixels>) -> Option<dinorex_term::Position> {
        Some(self.grid.as_ref()?.position(pointer))
    }

    fn open_menu(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(at) = self.position(position) else {
            return;
        };
        let search = self.find_link(at, cx, move |view, link, cx| {
            let target = link.as_ref().map(|link| link.target.clone());
            view.links.menu = link;
            cx.emit(TerminalEvent::Menu {
                position,
                link: target,
            });
        });
        self.links.asked = Some(search);
    }

    /// Shows or hides the link under the pointer. `None`: no link is wanted.
    fn point_at_link(&mut self, at: Option<dinorex_term::Position>, cx: &mut Context<Self>) {
        match self.links.point(at, &self.frame) {
            Pointed::Same => {}
            Pointed::Nothing => cx.notify(),
            Pointed::Look(at) => self.look_for_link(at, cx),
        }
    }

    /// The modifier of links went down or up while the pointer stayed.
    pub(crate) fn link_key_changed(
        &mut self,
        modifiers: Modifiers,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let pointer = window.mouse_position();
        let wanted = modifiers.control && self.mouse.pane.contains(&pointer);
        let at = self.position(pointer).filter(|_| wanted);
        self.point_at_link(at, cx);
    }
}

/// The wheel, the pages and the scrollbar.
impl TerminalView {
    fn wheel(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let row_height = self
            .grid
            .map_or(Pixels::from(1.0), |grid| grid.row_height());
        let (columns, rows, smooth) = match event.delta {
            ScrollDelta::Lines(lines) => (-lines.x, -lines.y, false),
            ScrollDelta::Pixels(pixels) => (-pixels.x / row_height, -pixels.y / row_height, true),
        };
        if event.modifiers.control && Settings::get(cx).wheel_font_size {
            return self.wheel_font_size(rows, cx);
        }
        let Some(at) = self.position(event.position) else {
            return;
        };
        if self.program_has_wheel() {
            self.glide.stop();
            let modifiers = mods(event.modifiers);
            self.terminal
                .wheel(columns.into(), rows.into(), at, modifiers);
            return;
        }
        if !Settings::get(cx).smooth_scrolling {
            return self.scroll_rows(rows);
        }
        let now = Instant::now();
        let was_moving = self.glide.is_moving();
        if event.touch_phase == TouchPhase::Ended {
            self.glide.throw(now);
        } else if smooth {
            self.glide.touch(rows.into(), now);
            self.terminal.scroll(ScrollTo::Lines(rows.into()));
        } else {
            self.glide.wheel(rows.into());
        }
        if !was_moving && self.glide.is_moving() {
            self.glide_frame(window, cx);
        }
    }

    /// Without smooth scrolling: whole rows, at once.
    fn scroll_rows(&mut self, rows: f32) {
        // The other way: forget what is left.
        if self.mouse.part_of_row * rows < 0.0 {
            self.mouse.part_of_row = 0.0;
        }
        self.mouse.part_of_row += rows;
        let whole = self.mouse.part_of_row.trunc();
        self.mouse.part_of_row -= whole;
        if whole != 0.0 {
            self.terminal.scroll(ScrollTo::Lines(whole.into()));
        }
    }

    /// Moves the view a little for each frame of the window, until the scroll ends.
    fn glide_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.glide.is_moving() {
            return;
        }
        let rows = self.glide.step(Instant::now());
        let scroll = self.frame.scroll;
        let at_end = if rows < 0.0 {
            scroll.top == 0.0
        } else {
            scroll.at_bottom()
        };
        if at_end {
            return self.glide.stop();
        }
        self.terminal.scroll(ScrollTo::Lines(rows));
        cx.on_next_frame(window, Self::glide_frame);
    }

    fn wheel_font_size(&mut self, rows: f32, cx: &mut Context<Self>) {
        // One notch of the wheel is three lines.
        self.mouse.font_steps -= rows / 3.0;
        let steps = self.mouse.font_steps.trunc();
        if steps != 0.0 {
            self.mouse.font_steps -= steps;
            self.change_font_size(steps, cx);
        }
    }

    pub(crate) fn scroll_page_up(
        &mut self,
        _: &ScrollPageUp,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scroll_to(ScrollTo::Pages(-1.0), cx);
    }

    pub(crate) fn scroll_page_down(
        &mut self,
        _: &ScrollPageDown,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scroll_to(ScrollTo::Pages(1.0), cx);
    }

    pub(crate) fn scroll_to_top(
        &mut self,
        _: &ScrollToTop,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scroll_to(ScrollTo::Top, cx);
    }

    pub(crate) fn scroll_to_bottom(
        &mut self,
        _: &ScrollToBottom,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scroll_to(ScrollTo::Bottom, cx);
    }

    pub(crate) fn scroll_to(&mut self, to: ScrollTo, cx: &mut Context<Self>) {
        self.glide.stop();
        self.terminal.scroll(to);
        self.show_scrollbar(cx);
    }

    /// Takes the bar if it is on screen and under the pointer.
    fn hold_scrollbar(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        if self.scrollbar.opacity(Instant::now()) == 0.0 {
            return false;
        }
        let Some(thumb) = scroll::thumb(self.mouse.pane, self.frame.scroll) else {
            return false;
        };
        // The edge of the pane counts too: it is easier to hit.
        let on_thumb = pointer.x >= thumb.left() - thumb.size.width
            && pointer.y >= thumb.top()
            && pointer.y <= thumb.bottom();
        if on_thumb {
            self.scrollbar.held = Some(pointer.y - thumb.top());
            cx.notify();
        }
        on_thumb
    }

    fn drag_scrollbar(&mut self, top: Pixels, cx: &mut Context<Self>) {
        let scroll = self.frame.scroll;
        if let Some(thumb) = scroll::thumb(self.mouse.pane, scroll) {
            let row = scroll::row_at(self.mouse.pane, thumb, top, scroll);
            self.terminal.scroll(ScrollTo::Row(row));
            cx.notify();
        }
    }

    /// Shows the bar, and wakes the view when it must fade.
    pub(crate) fn show_scrollbar(&mut self, cx: &mut Context<Self>) {
        self.scrollbar.show(Instant::now());
        cx.notify();
        if self.scrollbar_timer.is_some() {
            return;
        }
        self.scrollbar_timer = Some(cx.spawn(async move |view, cx| {
            loop {
                let delay = view.read_with(cx, |view, _| view.scrollbar.delay(Instant::now()));
                match delay {
                    Ok(delay) if !delay.is_zero() => cx.background_executor().timer(delay).await,
                    _ => break,
                }
            }
            let _ = view.update(cx, |view, cx| {
                view.scrollbar_timer = None;
                cx.notify();
            });
        }));
    }
}

fn server_button(button: MouseButton) -> Option<rex_client::MouseButton> {
    match button {
        MouseButton::Left => Some(rex_client::MouseButton::Left),
        MouseButton::Middle => Some(rex_client::MouseButton::Middle),
        MouseButton::Right => Some(rex_client::MouseButton::Right),
        MouseButton::Navigate(_) => None,
    }
}
