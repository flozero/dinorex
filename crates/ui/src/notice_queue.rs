//! Which notice shows, and until when. The newest one is in front, and the ones behind it wait:
//! closing a notice brings back the one before it.

use crate::{Notice, NoticeKind, Settings};
use std::time::{Duration, Instant};

pub struct Waiting {
    /// Never used twice.
    pub id: u64,
    pub notice: Notice,
    /// `None` for a notice that stays until it is closed.
    left: Option<Duration>,
}

pub struct NoticeQueue {
    /// The one in front is the last.
    stack: Vec<Waiting>,
    /// Since when the time of the front one runs. It does not run under the pointer.
    running_since: Option<Instant>,
    held: bool,
    next_id: u64,
}

impl Default for NoticeQueue {
    fn default() -> Self {
        Self {
            stack: Vec::new(),
            running_since: None,
            held: false,
            next_id: 1,
        }
    }
}

/// How long this kind of notice stays.
pub fn duration(kind: NoticeKind, settings: &Settings) -> Option<Duration> {
    match kind {
        NoticeKind::Info | NoticeKind::Done => Some(settings.notice_duration),
        NoticeKind::Warning => Some(settings.warning_duration),
        NoticeKind::Error | NoticeKind::Busy(_) => None,
    }
}

impl NoticeQueue {
    pub fn front(&self) -> Option<&Waiting> {
        self.stack.last()
    }

    pub fn has_topic(&self, topic: &str) -> bool {
        let mut waiting = self.stack.iter();
        waiting.any(|waiting| waiting.notice.topic.as_deref() == Some(topic))
    }

    /// Puts a notice in front. One about the same topic changes where it is, and comes in front
    /// too unless it only tells how far a work is.
    pub fn push(&mut self, notice: Notice, duration: Option<Duration>, now: Instant) {
        self.change(now, |queue| {
            let topic = notice.topic.clone();
            let same = queue
                .stack
                .iter()
                .position(|waiting| topic.is_some() && waiting.notice.topic == topic);
            if let Some(place) = same {
                let old = &mut queue.stack[place];
                let is_busy = |kind| matches!(kind, NoticeKind::Busy(_));
                if is_busy(old.notice.kind) && is_busy(notice.kind) {
                    old.notice = notice;
                    return;
                }
                queue.stack.remove(place);
            }
            queue.stack.push(Waiting {
                id: queue.next_id,
                notice,
                left: duration,
            });
            queue.next_id += 1;
        });
    }

    pub fn close(&mut self, id: u64, now: Instant) {
        self.change(now, |queue| queue.stack.retain(|waiting| waiting.id != id));
    }

    pub fn close_topic(&mut self, topic: &str, now: Instant) {
        self.change(now, |queue| {
            let about = |waiting: &Waiting| waiting.notice.topic.as_deref() == Some(topic);
            queue.stack.retain(|waiting| !about(waiting))
        });
    }

    /// A notice stays while the pointer is over it.
    pub fn hold(&mut self, held: bool, now: Instant) {
        self.change(now, |queue| queue.held = held);
    }

    /// When the front notice goes away by itself.
    pub fn deadline(&self) -> Option<Instant> {
        Some(self.running_since? + self.front()?.left?)
    }

    /// Closes the front notice if its time is over.
    pub fn expire(&mut self, now: Instant) {
        if self.deadline().is_some_and(|deadline| deadline <= now)
            && let Some(id) = self.front().map(|front| front.id)
        {
            self.close(id, now);
        }
    }

    /// Stops the time of the front notice, changes the stack, and starts the time of the one that
    /// is in front then.
    fn change(&mut self, now: Instant, change: impl FnOnce(&mut Self)) {
        if let Some(since) = self.running_since.take()
            && let Some(front) = self.stack.last_mut()
        {
            let spent = now.saturating_duration_since(since);
            front.left = front.left.map(|left| left.saturating_sub(spent));
        }
        change(self);
        if self.stack.is_empty() {
            // The pointer is no longer over a notice, and nothing will tell it.
            self.held = false;
        }
        self.running_since = (!self.held && !self.stack.is_empty()).then_some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    fn front(queue: &NoticeQueue) -> Option<&str> {
        Some(&queue.front()?.notice.title)
    }

    fn info(title: &'static str) -> Notice {
        Notice::new(NoticeKind::Info, title)
    }

    #[test]
    fn the_newest_is_in_front_and_the_older_comes_back() {
        let now = Instant::now();
        let mut queue = NoticeQueue::default();
        queue.push(Notice::new(NoticeKind::Error, "error"), None, now);
        queue.push(info("news"), Some(5 * SECOND), now);
        assert_eq!(front(&queue), Some("news"));
        queue.expire(now + 4 * SECOND);
        assert_eq!(front(&queue), Some("news"));
        queue.expire(now + 5 * SECOND);
        assert_eq!(front(&queue), Some("error"));
        assert_eq!(queue.deadline(), None, "errors stay");
    }

    #[test]
    fn time_runs_only_in_front_and_away_from_the_pointer() {
        let now = Instant::now();
        let mut queue = NoticeQueue::default();
        queue.push(info("first"), Some(5 * SECOND), now);
        queue.push(info("second"), Some(5 * SECOND), now + 2 * SECOND);
        queue.hold(true, now + 3 * SECOND);
        assert_eq!(queue.deadline(), None);
        queue.expire(now + 60 * SECOND);
        assert_eq!(front(&queue), Some("second"));
        queue.hold(false, now + 60 * SECOND);
        assert_eq!(queue.deadline(), Some(now + 64 * SECOND));
        queue.expire(now + 64 * SECOND);
        assert_eq!(queue.deadline(), Some(now + 67 * SECOND));
    }

    #[test]
    fn a_topic_has_one_notice() {
        let now = Instant::now();
        let mut queue = NoticeQueue::default();
        queue.push(info("closed a").about("closed"), Some(SECOND), now);
        queue.push(info("other"), Some(SECOND), now);
        queue.push(info("closed b").about("closed"), Some(SECOND), now);
        assert_eq!(front(&queue), Some("closed b"));
        queue.close_topic("closed", now);
        assert_eq!(front(&queue), Some("other"));
        assert_eq!(queue.stack.len(), 1);
    }

    #[test]
    fn progress_does_not_come_back_in_front() {
        let now = Instant::now();
        let mut queue = NoticeQueue::default();
        let upload = |progress| Notice::new(NoticeKind::Busy(progress), "upload").about("upload");
        queue.push(upload(Some(10)), None, now);
        queue.push(info("news"), Some(SECOND), now);
        queue.push(upload(Some(20)), None, now);
        assert_eq!(front(&queue), Some("news"));
        queue.expire(now + SECOND);
        assert_eq!(
            queue.front().unwrap().notice.kind,
            NoticeKind::Busy(Some(20))
        );
    }

    #[test]
    fn the_pointer_does_not_hold_the_next_notice() {
        let now = Instant::now();
        let mut queue = NoticeQueue::default();
        queue.push(info("closed by a click"), Some(SECOND), now);
        queue.hold(true, now);
        let id = queue.front().unwrap().id;
        queue.close(id, now);
        queue.push(info("next"), Some(SECOND), now);
        assert!(queue.deadline().is_some());
    }
}
