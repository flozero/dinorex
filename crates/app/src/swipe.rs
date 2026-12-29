//! Two fingers that go sideways over the panes show or hide the sidebar.

use crate::workspace::Workspace;
use dinorex_ui::{Settings, SidebarSwipe};
use gpui::{
    App, DispatchPhase, Entity, HitboxBehavior, IntoElement, Pixels, Point, ScrollDelta,
    ScrollEvent, Styled, TouchPhase, Window, canvas, px,
};
use std::time::{Duration, Instant};

/// From here on, it is clear where the fingers go.
const CLEAR: Pixels = px(12.);
const FAR: Pixels = px(70.);
/// Fingers that rest longer start again. The end of a gesture is not always told.
const REST: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Way {
    #[default]
    Unclear,
    Sideways,
    /// It has moved the sidebar already.
    Done,
    /// The fingers scroll.
    Scroll,
}

#[derive(Debug, Default)]
pub struct Swipe {
    way: Way,
    moved: Point<Pixels>,
    last: Option<Instant>,
}

#[derive(Debug, PartialEq)]
enum Heard {
    /// The terminal has it.
    Scroll,
    Swipe,
    Toggle,
}

impl Swipe {
    /// These fingers move the sidebar: the rest of their way is not for a program.
    fn is_on(&self, now: Instant) -> bool {
        let is_same = self
            .last
            .is_some_and(|last| now.duration_since(last) <= REST);
        is_same && matches!(self.way, Way::Sideways | Way::Done)
    }

    fn hear(&mut self, delta: Point<Pixels>, has_ended: bool, now: Instant) -> Heard {
        let is_new = self.last.is_none_or(|last| now.duration_since(last) > REST);
        if is_new {
            *self = Self::default();
        }
        if has_ended {
            let was_swipe = matches!(self.way, Way::Sideways | Way::Done);
            *self = Self::default();
            return if was_swipe {
                Heard::Swipe
            } else {
                Heard::Scroll
            };
        }
        self.last = Some(now);
        self.moved += delta;
        let (x, y) = (self.moved.x.abs(), self.moved.y.abs());
        if self.way == Way::Unclear && x.max(y) > CLEAR {
            self.way = if x > y * 2. {
                Way::Sideways
            } else {
                Way::Scroll
            };
        }
        match self.way {
            Way::Unclear | Way::Scroll => Heard::Scroll,
            Way::Sideways if x > FAR => {
                self.way = Way::Done;
                Heard::Toggle
            }
            Way::Sideways | Way::Done => Heard::Swipe,
        }
    }
}

/// Lies over the panes, and hears the fingers before them.
pub fn layer(workspace: &Entity<Workspace>, cx: &App) -> Option<impl IntoElement + use<>> {
    let settings = Settings::get(cx);
    let wants_alt = match settings.sidebar_swipe {
        SidebarSwipe::Off => return None,
        SidebarSwipe::Swipe => false,
        SidebarSwipe::AltSwipe => true,
    };
    let shown = workspace.read(cx);
    if !shown.tabs_place(cx).is_sidebar() || !shown.has_tabs(cx) {
        return None;
    }
    let workspace = workspace.clone();
    let hear = move |event: &ScrollEvent, window: &mut Window, cx: &mut App| {
        // A wheel has lines.
        let ScrollDelta::Pixels(delta) = event.delta else {
            return;
        };
        let modifiers = event.modifiers;
        if modifiers.alt != wants_alt || modifiers.control || modifiers.shift {
            return;
        }
        let has_ended = event.touch_phase == TouchPhase::Ended;
        workspace.update(cx, |workspace, cx| {
            let now = Instant::now();
            let mut terminals = workspace.terminals().into_iter();
            if !workspace.swipe.is_on(now)
                && terminals.any(|terminal| terminal.read(cx).sends_wheel(window))
            {
                workspace.swipe = Swipe::default();
                return;
            }
            let heard = workspace.swipe.hear(delta, has_ended, now);
            if heard != Heard::Scroll {
                cx.stop_propagation();
                window.prevent_default();
            }
            if heard == Heard::Toggle {
                workspace.toggle_sidebar(cx);
            }
        });
    };
    let layer = canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && hitbox.should_handle_scroll(window) {
                    hear(event, window, cx);
                }
            });
        },
    );
    Some(layer.absolute().top_0().left_0().size_full())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::point;

    /// What is heard for each of these moves, 10 ms apart.
    fn heard(swipe: &mut Swipe, start: Instant, moves: &[(f32, f32)]) -> Vec<Heard> {
        let moves = moves.iter().zip(1..);
        let heard = moves.map(|((x, y), index)| {
            let now = start + Duration::from_millis(10) * index;
            swipe.hear(point(px(*x), px(*y)), false, now)
        });
        heard.collect()
    }

    #[test]
    fn a_swipe_moves_the_sidebar_once() {
        let (mut swipe, start) = (Swipe::default(), Instant::now());
        let first = heard(
            &mut swipe,
            start,
            &[(5., 1.), (30., 2.), (50., 0.), (90., 9.)],
        );
        assert_eq!(
            first,
            [Heard::Scroll, Heard::Swipe, Heard::Toggle, Heard::Swipe]
        );
        // The fingers were lifted: another one.
        let later = start + Duration::from_secs(1);
        assert_eq!(heard(&mut swipe, later, &[(-80., 0.)]), [Heard::Toggle]);
        assert_eq!(swipe.hear(Point::default(), true, later), Heard::Swipe);
    }

    #[test]
    fn a_scroll_stays_one() {
        let (mut swipe, start) = (Swipe::default(), Instant::now());
        let moves = [(2., 20.), (90., 0.), (90., 0.)];
        let all = heard(&mut swipe, start, &moves);
        assert!(all.iter().all(|heard| *heard == Heard::Scroll), "{all:?}");
    }
}
