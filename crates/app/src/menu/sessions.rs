//! The list that opens beside the menu of a tab, to choose the session it goes to.

use super::{Menu, frame, line};
use dinorex_ui::fading_text;
use gpui::{
    Anchor, AnyElement, Context, MouseButton, Pixels, ScrollHandle, SharedString, Window, anchored,
    deferred, div, prelude::*, px, relative,
};
use rex_client::SessionId;

const WIDEST: Pixels = px(260.);
const TALLEST: Pixels = px(320.);

#[derive(Default)]
pub struct SessionList {
    sessions: Vec<(SessionId, SharedString)>,
    open: bool,
    /// The line that has the arrows or the pointer.
    chosen: Option<usize>,
    scroll: ScrollHandle,
}

impl SessionList {
    pub fn new(sessions: Vec<(SessionId, SharedString)>) -> Self {
        Self {
            sessions,
            ..Self::default()
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self) {
        self.open = true;
    }

    pub fn close(&mut self) {
        (self.open, self.chosen) = (false, None);
    }

    /// Opens it with the arrows on its first line.
    pub fn enter(&mut self) {
        (self.open, self.chosen) = (true, Some(0));
    }

    pub fn chosen(&self) -> Option<&SessionId> {
        Some(&self.sessions.get(self.chosen?)?.0)
    }

    /// True when the key was for the list.
    pub fn key(&mut self, key: &str) -> bool {
        let Some(chosen) = self.chosen else {
            return false;
        };
        let count = self.sessions.len();
        match key {
            "down" => self.chosen = Some((chosen + 1) % count),
            "up" => self.chosen = Some((chosen + count - 1) % count),
            "left" => self.close(),
            _ => return false,
        }
        if let Some(chosen) = self.chosen {
            self.scroll.scroll_to_item(chosen);
        }
        true
    }
}

impl Menu {
    pub(super) fn session_list(
        &self,
        on_left: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut rows = Vec::new();
        for (index, (_, name)) in self.sessions.sessions.iter().enumerate() {
            let row = line(index, self.sessions.chosen == Some(index), true, cx)
                .on_mouse_move(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if this.sessions.chosen != Some(index) {
                        this.sessions.chosen = Some(index);
                        cx.notify();
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.run(window, cx);
                    }),
                )
                .child(fading_text(name.clone()));
            rows.push(row);
        }
        let list = frame(window, cx)
            .id("sessions")
            .flex()
            .flex_col()
            .max_w(WIDEST)
            .max_h(TALLEST)
            .overflow_y_scroll()
            .track_scroll(&self.sessions.scroll)
            .children(rows);
        // Its first line is level with the line of the menu.
        let place = div().absolute().top(px(-5.));
        let (place, corner) = match on_left {
            true => (place.left(px(-8.)), Anchor::TopRight),
            false => (place.left(relative(1.)).ml(px(8.)), Anchor::TopLeft),
        };
        let list = anchored()
            .anchor(corner)
            .snap_to_window_with_margin(px(8.))
            .child(list);
        deferred(place.child(list))
            .with_priority(1)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrows_go_to_the_list_only_once_it_is_entered() {
        let sessions = ["a", "b"].map(|name| (SessionId::new(name), name.into()));
        let mut list = SessionList::new(sessions.to_vec());
        list.open();
        assert!(!list.key("down"));
        list.enter();
        assert!(list.key("down"));
        assert_eq!(list.chosen(), Some(&SessionId::new("b")));
        assert!(list.key("down"));
        assert_eq!(list.chosen(), Some(&SessionId::new("a")));
        assert!(!list.key("enter"));
        assert!(list.key("left"));
        assert!(!list.is_open());
    }
}
