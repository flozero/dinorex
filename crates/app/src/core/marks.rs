//! What the user has seen, marked and muted. It is kept from one run to the next.

use super::closing;
use super::status::{Kind, Report, Shown, report};
use rex_client::{BlockId, State, Window, WindowId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime};

/// A program can say what it did a moment after it says that it is done.
const LATE_MESSAGE: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Marks {
    /// The last result of each pane.
    results: BTreeMap<BlockId, Found>,
    /// The panes to come back to.
    unread: BTreeSet<BlockId>,
    muted: BTreeSet<WindowId>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Found {
    kind: Kind,
    since: SystemTime,
    look: Look,
    /// It has no message yet.
    #[serde(skip)]
    is_bare: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum Look {
    New,
    Seen,
    /// The user took it out of Activity.
    Cleared,
}

impl Found {
    fn new(report: &Report) -> Self {
        Self {
            kind: report.kind,
            since: report.since.unwrap_or_else(SystemTime::now),
            look: Look::New,
            is_bare: report.message.is_none(),
        }
    }

    /// Whether `next` only adds a message to this one.
    fn is_completed_by(&self, next: &Self) -> bool {
        let later = next.since.duration_since(self.since).unwrap_or_default();
        self.is_bare && self.kind == next.kind && later < LATE_MESSAGE
    }
}

impl Marks {
    /// Follows the results of programs. Hidden ones count too: they can be shown again.
    pub fn update(&mut self, state: &State) {
        for (block, status) in &state.blocks {
            let result = report(status, Shown::ALL).filter(|report| report.kind.is_result());
            let known = self.results.get_mut(block);
            match (result, known) {
                (Some(result), None) => {
                    self.results.insert(block.clone(), Found::new(&result));
                }
                (Some(result), Some(known)) => {
                    // A program that does not say when has the same result until it works again.
                    if result.since.is_none_or(|since| since == known.since)
                        && known.kind == result.kind
                    {
                        continue;
                    }
                    let mut next = Found::new(&result);
                    if known.is_completed_by(&next) {
                        next.look = known.look;
                    }
                    *known = next;
                }
                (None, Some(known)) if status.programs.is_empty() => known.is_bare = false,
                (None, Some(_)) => drop(self.results.remove(block)),
                (None, None) => {}
            }
        }
        // Before everything is read, nothing is known to be gone.
        let is_read = |session: &std::sync::Arc<rex_client::Session>| !session.windows.is_empty();
        if state.is_connected() && !state.sessions.is_empty() && state.sessions.iter().all(is_read)
        {
            let has_pane = |block: &BlockId| state.session_of(block).is_some();
            self.results.retain(|block, _| has_pane(block));
            self.unread.retain(has_pane);
            let has_tab = |tab: &WindowId| {
                let mut sessions = state.sessions.iter();
                sessions.any(|session| session.window(tab).is_some())
            };
            self.muted.retain(has_tab);
        }
    }

    pub fn is_seen(&self, block: &BlockId) -> bool {
        self.results
            .get(block)
            .is_some_and(|found| found.look != Look::New)
    }

    pub fn is_cleared(&self, block: &BlockId) -> bool {
        self.results
            .get(block)
            .is_some_and(|found| found.look == Look::Cleared)
    }

    pub fn result(&self, block: &BlockId) -> Option<closing::Result> {
        let found = self.results.get(block)?;
        Some(closing::Result {
            age: found.since.elapsed().unwrap_or_default(),
            seen: found.look != Look::New,
        })
    }

    /// The panes of this window are on screen. True when that changes something.
    pub fn see(&mut self, window: &Window) -> bool {
        let mut changed = false;
        for block in window.blocks() {
            if !window.is_visible(&block.id) {
                continue;
            }
            if let Some(found) = self.results.get_mut(&block.id)
                && found.look == Look::New
            {
                found.look = Look::Seen;
                changed = true;
            }
        }
        changed
    }

    /// The user comes to this window: the mark to come back to it has done its work.
    pub fn visit(&mut self, window: &Window) -> bool {
        let mut changed = false;
        for block in window.blocks() {
            changed |= self.unread.remove(&block.id);
        }
        changed
    }

    pub fn read(&mut self, block: &BlockId) {
        self.unread.remove(block);
        if let Some(found) = self.results.get_mut(block)
            && found.look == Look::New
        {
            found.look = Look::Seen;
        }
    }

    /// The user takes this result out of Activity. False when the pane has none.
    pub fn clear(&mut self, block: &BlockId) -> bool {
        let unread = self.unread.remove(block);
        let found = self.results.get_mut(block);
        let cleared = found.is_some_and(|found| {
            std::mem::replace(&mut found.look, Look::Cleared) != Look::Cleared
        });
        unread || cleared
    }

    pub fn is_unread(&self, block: &BlockId) -> bool {
        self.unread.contains(block)
    }

    pub fn set_unread(&mut self, block: &BlockId) {
        self.unread.insert(block.clone());
    }

    pub fn is_muted(&self, tab: &WindowId) -> bool {
        self.muted.contains(tab)
    }

    pub fn set_muted(&mut self, tab: &WindowId, muted: bool) {
        match muted {
            true => self.muted.insert(tab.clone()),
            false => self.muted.remove(tab),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::super::status::tests::says;
    use super::*;
    use rex_client::{BlockStatus, ProgramState};
    use std::sync::Arc;

    fn done_at(seconds: u64, message: Option<&str>) -> BlockStatus {
        let mut status = says(ProgramState::Done);
        let program = &mut status.programs[0];
        program.updated_at = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds));
        program.msg = message.map(str::to_owned);
        status
    }

    fn follow(marks: &mut Marks, status: BlockStatus) {
        let mut state = State::default();
        state.blocks.insert(pane(), Arc::new(status));
        marks.update(&state);
    }

    fn pane() -> BlockId {
        BlockId::new("pane")
    }

    fn seen(status: BlockStatus) -> Marks {
        let mut marks = Marks::default();
        follow(&mut marks, status);
        assert!(!marks.is_seen(&pane()));
        marks.results.get_mut(&pane()).unwrap().look = Look::Seen;
        marks
    }

    #[test]
    fn a_result_seen_before_a_restart_is_no_news() {
        let marks = seen(done_at(5, None));
        let file = serde_json::to_string(&marks).unwrap();
        let mut marks: Marks = serde_json::from_str(&file).unwrap();
        // The pane is there before its status.
        follow(&mut marks, BlockStatus::default());
        follow(&mut marks, done_at(5, None));
        assert!(marks.is_seen(&pane()));
        follow(&mut marks, done_at(900, None));
        assert!(!marks.is_seen(&pane()));
    }

    #[test]
    fn a_message_that_comes_late_is_the_same_result() {
        let mut marks = seen(done_at(5, None));
        follow(&mut marks, done_at(9, Some("All tests pass")));
        assert!(marks.is_seen(&pane()));
        follow(&mut marks, done_at(12, Some("Another turn")));
        assert!(!marks.is_seen(&pane()));
    }

    #[test]
    fn a_cleared_result_comes_back_with_the_next_one() {
        let mut marks = seen(done_at(5, Some("one")));
        assert!(marks.clear(&pane()) && marks.is_cleared(&pane()));
        assert!(!marks.clear(&pane()));
        follow(&mut marks, says(ProgramState::Working));
        follow(&mut marks, done_at(9, Some("two")));
        assert!(!marks.is_cleared(&pane()) && !marks.is_seen(&pane()));
    }

    #[test]
    fn a_result_without_a_time_stays_the_same() {
        let mut marks = seen(says(ProgramState::Done));
        follow(&mut marks, says(ProgramState::Done));
        assert!(marks.is_seen(&pane()));
    }
}
