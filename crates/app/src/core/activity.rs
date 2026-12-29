//! The list of the panes whose program says something.

use super::says::short_age;
use super::status::{Badge, Kind, Report};
use super::{Core, Title};
use dinorex_ui::{ActivityGrouping, Tile};
use gpui::SharedString;
use rex_client::{Block, BlockId, Session, SessionId, Window, WindowId};
use std::cmp::Reverse;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub session: SessionId,
    pub session_name: SharedString,
    pub tab: WindowId,
    pub pane: BlockId,
    pub title: Title,
    pub tile: Tile,
    /// `None` for a pane that is only marked as unread.
    pub report: Option<Report>,
    pub badge: Option<Badge>,
    pub muted: bool,
    /// Since when the program says that.
    pub age: Option<SharedString>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub title: SharedString,
    /// These panes wait for the user.
    pub is_urgent: bool,
    pub entries: Vec<Entry>,
}

/// In the order of the list.
const PRIORITIES: [(Option<Kind>, &str); 6] = [
    (Some(Kind::Blocked), "Blocked"),
    (Some(Kind::Failed), "Failed"),
    (Some(Kind::Working), "Working"),
    (Some(Kind::Done), "Done"),
    (None, "Unread"),
    (Some(Kind::Idle), "Idle"),
];

impl Core {
    /// `idle`: with the programs that say that they do nothing. `filter` is in small letters.
    pub fn activity(&self, grouping: ActivityGrouping, idle: bool, filter: &str) -> Vec<Group> {
        if !self.shown.tabs {
            return Vec::new();
        }
        let mut entries = Vec::new();
        for session in &self.state.sessions {
            for tab in &session.windows {
                let panes = tab
                    .blocks()
                    .filter_map(|block| self.entry(session, tab, block));
                entries.extend(panes);
            }
        }
        entries.retain(|entry| (idle || entry.kind() != Some(Kind::Idle)) && entry.has(filter));
        match grouping {
            ActivityGrouping::Priority => by_priority(entries),
            ActivityGrouping::Session => by_session(entries),
        }
    }

    fn entry(&self, session: &Session, tab: &Window, block: &Block) -> Option<Entry> {
        let is_cleared = self.marks.is_cleared(&block.id);
        let is_result = |report: &Report| report.kind.is_result();
        let report = self.report(&block.id);
        let report = report.filter(|report| !(is_cleared && is_result(report)));
        let is_idle = report
            .as_ref()
            .is_some_and(|report| report.kind == Kind::Idle);
        let is_unread = self.marks.is_unread(&block.id);
        if report.is_none() && !is_unread {
            return None;
        }
        // The name that the user gave to the tab says more than the program.
        let is_named = tab.custom_label().is_some_and(|name| !name.is_empty());
        let title = match is_named && tab.blocks().count() == 1 {
            true => self.tab(tab).title,
            false => self.block_title(block),
        };
        Some(Entry {
            session: session.id.clone(),
            session_name: session.label.clone().into(),
            tab: tab.id.clone(),
            pane: block.id.clone(),
            title,
            tile: self.block_tile(block),
            age: report.as_ref().filter(|_| !is_idle).and_then(|report| {
                let since = report.since?.elapsed().unwrap_or_default();
                short_age(since).map(Into::into)
            }),
            // A mark says more than a program at rest.
            report: report.filter(|_| !(is_idle && is_unread)),
            badge: self.badge(&block.id),
            muted: self.marks.is_muted(&tab.id),
        })
    }

    /// Whether something waits for a look: a question, a result, or a pane marked as unread.
    pub fn wants_attention(&self) -> bool {
        let mut sessions = self.state.sessions.iter();
        sessions.any(|session| self.session_wants_attention(session))
    }

    pub fn session_wants_attention(&self, session: &Session) -> bool {
        self.waiting_in(session).next().is_some()
    }

    /// The tabs that want attention are the ones that are not muted.
    fn waiting_in<'a>(
        &'a self,
        session: &'a Session,
    ) -> impl Iterator<Item = (&'a Window, &'a Block)> {
        let tabs = session.windows.iter();
        let tabs = tabs.filter(|tab| self.shown.tabs && !self.marks.is_muted(&tab.id));
        tabs.flat_map(|tab| tab.blocks().map(move |block| (tab, block)))
            .filter(|(_, block)| self.badge(&block.id).is_some())
    }

    /// The tab of the session where a program waits for the user. The one that is active comes
    /// first.
    pub fn blocked_tab(&self, session: &Session) -> Option<WindowId> {
        let is_blocked = |block: &Block| self.badge(&block.id) == Some(Badge::Blocked);
        let waiting = self.waiting_in(session);
        let blocked = waiting.filter(|(_, block)| is_blocked(block));
        let is_other = |tab: &Window| Some(&tab.id) != session.active_window.as_ref();
        let (tab, _) = blocked.min_by_key(|(tab, _)| is_other(tab))?;
        Some(tab.id.clone())
    }

    /// The next pane that waits for a look, or the one before, in the order of the tabs.
    pub fn next_waiting(
        &self,
        from: Option<&BlockId>,
        forward: bool,
    ) -> Option<(SessionId, BlockId)> {
        let mut panes = Vec::new();
        for session in &self.state.sessions {
            for tab in &session.windows {
                panes.extend(tab.blocks().map(|block| (session, block)));
            }
        }
        if !forward {
            panes.reverse();
        }
        let here = from.and_then(|from| panes.iter().position(|(_, block)| block.id == *from));
        // Starts after the current pane, and comes back to it at the end.
        panes.rotate_left(here.map_or(0, |here| here + 1));
        let waits = |(session, block): &(&std::sync::Arc<Session>, &Block)| {
            let mut waiting = self.waiting_in(session);
            waiting.any(|(_, other)| other.id == block.id)
        };
        let (session, block) = panes.into_iter().find(waits)?;
        Some((session.id.clone(), block.id.clone()))
    }
}

impl Entry {
    pub fn kind(&self) -> Option<Kind> {
        Some(self.report.as_ref()?.kind)
    }

    fn has(&self, filter: &str) -> bool {
        let message = self
            .report
            .as_ref()
            .and_then(|report| report.message.as_deref());
        let texts = [
            &self.title.plain(),
            &*self.session_name,
            message.unwrap_or_default(),
        ];
        texts
            .iter()
            .any(|text| text.to_lowercase().contains(filter))
    }
}

fn by_priority(mut entries: Vec<Entry>) -> Vec<Group> {
    let newest = |entry: &Entry| Reverse(entry.report.as_ref().and_then(|report| report.since));
    entries.sort_by_key(newest);
    let group = |(kind, title): (Option<Kind>, &'static str)| Group {
        title: title.into(),
        is_urgent: kind == Some(Kind::Blocked),
        entries: entries
            .extract_if(.., |entry| entry.kind() == kind)
            .collect(),
    };
    let groups = PRIORITIES.into_iter().map(group);
    groups.filter(|group| !group.entries.is_empty()).collect()
}

/// The entries are already in the order of the sessions.
fn by_session(entries: Vec<Entry>) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for entry in entries {
        match groups.last_mut() {
            Some(group) if group.entries[0].session == entry.session => group.entries.push(entry),
            _ => groups.push(Group {
                title: entry.session_name.clone(),
                is_urgent: false,
                entries: vec![entry],
            }),
        }
    }
    groups
}
