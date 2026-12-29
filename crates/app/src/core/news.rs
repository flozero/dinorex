//! What programs tell the user, one event for each thing that happens.

use super::Core;
use super::status::{Kind, Report, report};
use crate::untrusted::clean;
use gpui::Context;
use rex_client::{BlockEvent, BlockId, BlockStatus, SessionId, State, WindowId};
use std::time::{Duration, SystemTime};

/// An older report was there before the connection.
const FRESH: Duration = Duration::from_secs(30);
/// The longest text of a notification.
const TITLE: usize = 80;
const BODY: usize = 300;

#[derive(Clone, Debug, PartialEq)]
pub struct News {
    pub session: SessionId,
    pub tab: WindowId,
    pub block: BlockId,
    pub what: What,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// The main program of a pane does something else.
    Status(Report),
    /// The message of the last status has just come.
    Message(Report),
    /// A program asks for a notification. The title can be empty.
    Notification {
        title: String,
        body: String,
    },
    Bell,
}

impl Core {
    /// Compares the programs with the ones before.
    pub(super) fn follow_programs(&mut self, before: &State, cx: &mut Context<Self>) {
        let marks = self.marks.clone();
        self.marks.update(&self.state);
        if self.marks != marks {
            self.marks_changed(cx);
        }
        // What the app finds when it starts is no news either.
        let last_look = self.started.max(SystemTime::now() - FRESH);
        for (block, status) in &self.state.blocks {
            let old = before.blocks.get(block);
            if old.is_some_and(|old| std::sync::Arc::ptr_eq(old, status)) {
                continue;
            }
            if let Some(what) = change(old.map(|old| &**old), status, last_look, self.shown) {
                self.tell(block, what, cx);
            }
        }
    }

    pub(super) fn hear(&self, block: &BlockId, event: &BlockEvent, cx: &mut Context<Self>) {
        let what = match event {
            BlockEvent::Bell => What::Bell,
            BlockEvent::Notification { title, body } => What::Notification {
                title: clean(title, TITLE),
                body: clean(body, BODY),
            },
            _ => return,
        };
        self.tell(block, what, cx);
    }

    fn tell(&self, block: &BlockId, what: What, cx: &mut Context<Self>) {
        let session = self.state.session_of(block);
        let tab = session.and_then(|session| session.window_of(block));
        if let (Some(session), Some(tab)) = (session, tab) {
            cx.emit(News {
                session: session.id.clone(),
                tab: tab.id.clone(),
                block: block.clone(),
                what,
            });
        }
    }
}

fn change(
    before: Option<&BlockStatus>,
    now: &BlockStatus,
    last_look: SystemTime,
    shown: super::status::Shown,
) -> Option<What> {
    let now = report(now, shown)?;
    let since = now.since.filter(|_| now.kind != Kind::Idle)?;
    let before = before.filter(|before| before.knows_programs);
    // Compared with an earlier status, a change is news whatever the time: the connection can have
    // been lost for long, and the clock of the server can be late.
    if before.is_none() && since < last_look {
        return None;
    }
    let before = before.and_then(|before| report(before, shown));
    let Some(before) = before.filter(|before| before.kind == now.kind) else {
        return Some(What::Status(now));
    };
    // A program that works says a lot, and that is no news.
    if now.kind == Kind::Working || before.message == now.message {
        return None;
    }
    Some(match before.message {
        Some(_) => What::Status(now),
        None => What::Message(now),
    })
}

#[cfg(test)]
mod tests {
    use super::super::status::Shown;
    use super::super::status::tests::says;
    use super::*;
    use rex_client::ProgramState::{self, *};

    fn now(state: ProgramState, message: &str) -> BlockStatus {
        let mut status = says(state);
        status.knows_programs = true;
        let program = &mut status.programs[0];
        program.updated_at = Some(SystemTime::now());
        program.msg = Some(message.to_owned()).filter(|text| !text.is_empty());
        status
    }

    fn kind(before: Option<&BlockStatus>, after: &BlockStatus) -> Option<&'static str> {
        let last_look = SystemTime::now() - FRESH;
        Some(match change(before, after, last_look, Shown::ALL)? {
            What::Status(_) => "status",
            What::Message(_) => "message",
            _ => "other",
        })
    }

    #[test]
    fn a_change_is_told_once() {
        let done = now(Done, "");
        assert_eq!(kind(Some(&now(Working, "")), &done), Some("status"));
        assert_eq!(kind(None, &done), Some("status"));
        assert_eq!(kind(Some(&done), &now(Done, "")), None);
        assert_eq!(kind(Some(&done), &now(Done, "All pass")), Some("message"));
        let asks = now(Blocked, "Delete?");
        assert_eq!(kind(Some(&asks), &now(Blocked, "Push?")), Some("status"));
    }

    #[test]
    fn work_and_rest_are_no_news() {
        assert_eq!(kind(Some(&now(Working, "one")), &now(Working, "two")), None);
        assert_eq!(kind(Some(&now(Working, "one")), &now(Idle, "")), None);
    }

    fn old() -> BlockStatus {
        let mut old = now(Done, "");
        old.programs[0].updated_at = Some(SystemTime::now() - FRESH * 2);
        old
    }

    #[test]
    fn what_was_there_before_the_app_is_no_news() {
        assert_eq!(kind(None, &old()), None);
        // The title came first.
        let unread = BlockStatus {
            title: "make".into(),
            ..Default::default()
        };
        assert_eq!(kind(Some(&unread), &old()), None);
    }

    #[test]
    fn a_change_during_a_long_cut_is_news() {
        assert_eq!(kind(Some(&now(Working, "")), &old()), Some("status"));
        assert_eq!(kind(Some(&old()), &old()), None);
        let quiet = BlockStatus {
            knows_programs: true,
            ..Default::default()
        };
        assert_eq!(kind(Some(&quiet), &old()), Some("status"));
    }
}
