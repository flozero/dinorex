//! The notices of one window. The view covers the panes, and only its notice takes the mouse.

use crate::notice::Notice;
use crate::notice_queue::{NoticeQueue, duration};
use crate::{Motion, Settings, Theme, hairline, scaled};
use gpui::{
    App, BoxShadow, Context, Pixels, SharedString, Size, Task, Window, black, div, prelude::*, px,
};
use gpui_base::motion::{Presence, transition};
use std::rc::Rc;
use std::time::Instant;

/// From the edges of the panes.
const MARGIN: Pixels = px(9.);
const WIDEST: Pixels = px(575.);
/// The size of a notice when it starts to come, and at the end of its way out.
const SMALL: f32 = 0.93;

pub struct NoticeArea {
    queue: NoticeQueue,
    /// Written on the tooltip of the button that closes.
    shortcut: Option<SharedString>,
    shown: Option<Shown>,
    /// The notice whose place the shown one takes.
    replaced: Option<Notice>,
    /// Counts the notices, and the times the area was empty before one. For the animations.
    turn: usize,
    visit: usize,
    /// Closes the front notice when its time is over.
    timer: Option<Task<()>>,
    /// The width of the area. Set it before each drawing.
    pub width: Pixels,
}

/// The notice on screen. It stays a little after it is closed, to fade out.
struct Shown {
    id: u64,
    notice: Notice,
    leaving: bool,
}

impl NoticeArea {
    pub fn new(shortcut: Option<SharedString>) -> Self {
        Self {
            queue: NoticeQueue::default(),
            shortcut,
            shown: None,
            replaced: None,
            turn: 0,
            visit: 0,
            timer: None,
            width: WIDEST,
        }
    }

    /// The shortcut that closes the notice in front.
    pub fn set_shortcut(&mut self, shortcut: Option<SharedString>, cx: &mut Context<Self>) {
        if self.shortcut != shortcut {
            self.shortcut = shortcut;
            cx.notify();
        }
    }

    /// The notice in front.
    pub fn front(&self) -> Option<&Notice> {
        Some(&self.queue.front()?.notice)
    }

    pub fn show(&mut self, notice: Notice, cx: &mut Context<Self>) {
        let duration = duration(notice.kind, Settings::get(cx));
        self.queue.push(notice, duration, Instant::now());
        self.follow(cx);
    }

    /// Whether a notice about this topic is there, in front or not.
    pub fn has_topic(&self, topic: &str) -> bool {
        self.queue.has_topic(topic)
    }

    /// Closes the notice on screen.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        if let Some(front) = self.queue.front() {
            let id = front.id;
            self.close(id, cx);
        }
    }

    /// Closes the notice about this topic, when what it says is no longer true.
    pub fn dismiss_topic(&mut self, topic: &str, cx: &mut Context<Self>) {
        self.queue.close_topic(topic, Instant::now());
        self.follow(cx);
    }

    fn close(&mut self, id: u64, cx: &mut Context<Self>) {
        self.queue.close(id, Instant::now());
        self.follow(cx);
    }

    /// Shows what is now in front of the queue.
    fn follow(&mut self, cx: &mut Context<Self>) {
        match (self.queue.front(), &mut self.shown) {
            (Some(front), Some(shown)) if front.id == shown.id => {
                shown.notice = front.notice.clone();
            }
            (Some(front), shown) => {
                let next = Shown {
                    id: front.id,
                    notice: front.notice.clone(),
                    leaving: false,
                };
                let old = shown.replace(next).filter(|old| !old.leaving);
                if old.is_none() {
                    self.visit += 1;
                }
                self.replaced = old.map(|old| old.notice);
                self.turn += 1;
            }
            (None, Some(shown)) => shown.leaving = true,
            (None, None) => {}
        }
        self.timer = self.queue.deadline().map(|deadline| {
            cx.spawn(async move |this, cx| {
                let wait = deadline.saturating_duration_since(Instant::now());
                cx.background_executor().timer(wait).await;
                // It fails only when the window has closed.
                let _ = this.update(cx, |this, cx| {
                    this.queue.expire(Instant::now());
                    this.follow(cx);
                });
            })
        });
        cx.notify();
    }

    /// How far the shown notice has come in, and how far it has taken the place of the last one.
    fn progress(&mut self, window: &mut Window, cx: &mut App) -> Option<(f32, f32)> {
        let style = Settings::get(cx).animation;
        let leaving = self.shown.as_ref()?.leaving;
        let motion = match leaving {
            true => Motion::NoticeOut,
            false => Motion::NoticeIn,
        };
        let presence = Presence::new(format!("notice-{}", self.visit), !leaving)
            .transition(motion.transition(style))
            .sample(window, cx);
        if !presence.should_render() {
            self.shown = None;
            self.replaced = None;
            return None;
        }
        if self.replaced.is_none() {
            return Some((presence.progress, 1.));
        }
        let replacing = Presence::new(format!("notice-turn-{}", self.turn), true)
            .transition(Motion::NoticeReplace.transition(style))
            .sample(window, cx)
            .progress;
        if replacing >= 1. {
            self.replaced = None;
        }
        Some((presence.progress, replacing))
    }
}

impl Render for NoticeArea {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let area = div().size_full();
        let Some((present, replacing)) = self.progress(window, cx) else {
            return area;
        };
        let Some(shown) = &self.shown else {
            return area;
        };
        let widest = WIDEST.min(self.width - MARGIN * 2.);
        let wanted = shown.notice.size(widest, window);
        let policy = Motion::NoticeReplace.transition(Settings::get(cx).animation);
        let mut side = |name: &str, target: Pixels| {
            let id = format!("notice-{name}-{}", self.visit);
            transition(id, target, policy.clone(), window, cx)
        };
        let now = Size {
            width: side("width", wanted.width),
            height: side("height", wanted.height),
        };

        let (this, id) = (cx.entity(), shown.id);
        let close = Rc::new(move |_: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| this.close(id, cx))
        });
        let content = shown
            .notice
            .content(wanted, close, self.shortcut.clone(), cx);
        // The old text goes away first, then the new one comes.
        let old = self.replaced.as_ref().map(|old| {
            let size = old.size(widest, window);
            let content = old.content(size, Rc::new(|_, _| ()), None, cx);
            div().absolute().left_0().bottom_0().child(scaled(
                content,
                1.,
                (1. - replacing * 2.5).max(0.),
            ))
        });
        let new = scaled(content, 1., ((replacing - 0.3) / 0.7).max(0.));

        let theme = Theme::get(cx);
        let radius = now.height / 2.;
        let shade = if theme.dark { 0.35 } else { 0.1 };
        let shadow = BoxShadow::new(px(0.), px(2.), black().opacity(shade)).blur_radius(px(6.));
        let pill = div()
            .id("notice")
            .relative()
            .w(now.width)
            .h(now.height)
            .rounded(radius)
            .overflow_hidden()
            .bg(theme.surfaces.notice)
            .shadow(vec![shadow])
            .occlude()
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.queue.hold(*hovered, Instant::now());
                this.follow(cx);
            }))
            .children(old)
            .child(new)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(radius)
                    .border(hairline(window))
                    .border_color(theme.surfaces.notice_edge),
            );

        let (x, y) = Settings::get(cx).notice_position.anchor();
        let pill = scaled(pill, SMALL + (1. - SMALL) * present, present).around(x, y);
        let area = area.flex().p(MARGIN);
        let area = match x {
            0. => area.justify_start(),
            1. => area.justify_end(),
            _ => area.justify_center(),
        };
        let area = match y {
            0. => area.items_start(),
            _ => area.items_end(),
        };
        area.child(pill)
    }
}
