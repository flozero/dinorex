//! Which windows are open and what each one shows.

use super::WindowMemory;
use std::time::{Duration, Instant};

/// Windows that close this close together are closed by one thing, such as the end of the
/// desktop session: they come back together.
const TOGETHER: Duration = Duration::from_secs(3);

/// `Id` is the id of a window of GPUI.
pub struct WindowList<Id> {
    /// The one used last is the last.
    open: Vec<(Id, WindowMemory)>,
    closed: Vec<(Instant, WindowMemory)>,
}

impl<Id> Default for WindowList<Id> {
    fn default() -> Self {
        Self {
            open: Vec::new(),
            closed: Vec::new(),
        }
    }
}

impl<Id: Copy + PartialEq> WindowList<Id> {
    fn place(&self, id: Id) -> Option<usize> {
        self.open.iter().position(|(other, _)| *other == id)
    }

    /// Notes what a window shows. A new one counts as the one used last.
    pub fn set(&mut self, id: Id, memory: WindowMemory) {
        match self.place(id) {
            Some(place) => self.open[place].1 = memory,
            None => self.open.push((id, memory)),
        }
    }

    /// The user has gone to this window.
    pub fn used(&mut self, id: Id) {
        if let Some(place) = self.place(id) {
            let window = self.open.remove(place);
            self.open.push(window);
        }
    }

    pub fn close(&mut self, id: Id, now: Instant) {
        if let Some(place) = self.place(id) {
            let (_, memory) = self.open.remove(place);
            self.closed.push((now, memory));
        }
    }

    pub fn last(&self) -> Option<Id> {
        self.open.last().map(|(id, _)| *id)
    }

    pub fn memory(&self, id: Id) -> Option<&WindowMemory> {
        self.place(id).map(|place| &self.open[place].1)
    }

    /// Whether it is the window used last among the ones that show this session. The tab of the
    /// session on the server is the tab of that window.
    pub fn leads(&self, id: Id, session: &str) -> bool {
        let mut newest_first = self.open.iter().rev();
        let shows = |memory: &WindowMemory| memory.session.as_deref() == Some(session);
        newest_first
            .find(|(_, memory)| shows(memory))
            .is_none_or(|(other, _)| *other == id)
    }

    /// The window made for this tab.
    pub fn holder(&self, tab: &str) -> Option<Id> {
        let mut windows = self.open.iter();
        let is_for = |memory: &WindowMemory| memory.only_tab && memory.tab.as_deref() == Some(tab);
        windows
            .find(|(_, memory)| is_for(memory))
            .map(|(id, _)| *id)
    }

    pub fn count(&self) -> usize {
        self.open.len()
    }

    /// Whether a window shows this tab.
    pub fn shows(&self, tab: &str) -> bool {
        let mut windows = self.open.iter();
        windows.any(|(_, memory)| memory.tab.as_deref() == Some(tab))
    }

    pub fn shows_session(&self, session: &str) -> bool {
        let mut windows = self.open.iter();
        windows.any(|(_, memory)| memory.session.as_deref() == Some(session))
    }

    /// The windows to open at the next start.
    pub fn to_restore(&self) -> Vec<WindowMemory> {
        if !self.open.is_empty() {
            return self.open.iter().map(|(_, memory)| memory.clone()).collect();
        }
        let Some((end, _)) = self.closed.last() else {
            return Vec::new();
        };
        let together = |at: &Instant| end.duration_since(*at) < TOGETHER;
        let closed = self.closed.iter().filter(|(at, _)| together(at));
        closed.map(|(_, memory)| memory.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn showing(session: &str, tab: &str) -> WindowMemory {
        WindowMemory {
            session: Some(session.to_owned()),
            tab: Some(tab.to_owned()),
            ..Default::default()
        }
    }

    fn two() -> WindowList<u8> {
        let mut windows = WindowList::default();
        windows.set(1, showing("a", "a1"));
        windows.set(2, showing("a", "a2"));
        windows
    }

    #[test]
    fn the_window_used_last_leads_its_session() {
        let mut windows = two();
        assert!(windows.leads(2, "a") && !windows.leads(1, "a"));
        windows.used(1);
        assert!(windows.leads(1, "a") && !windows.leads(2, "a"));
        assert_eq!(windows.last(), Some(1));
        windows.set(1, showing("b", "b1"));
        assert!(windows.leads(1, "b") && windows.leads(2, "a"));
        assert!(windows.shows("a2") && !windows.shows("a1"));
    }

    #[test]
    fn a_window_closed_alone_does_not_come_back() {
        let mut windows = two();
        windows.close(1, Instant::now());
        assert_eq!(windows.to_restore(), [showing("a", "a2")]);
    }

    #[test]
    fn windows_closed_together_come_back_together() {
        let now = Instant::now();
        let mut windows = two();
        windows.set(3, showing("c", "c1"));
        windows.close(3, now);
        windows.close(1, now + Duration::from_secs(60));
        windows.close(2, now + Duration::from_secs(61));
        let expected = [showing("a", "a1"), showing("a", "a2")];
        assert_eq!(windows.to_restore(), expected);
    }

    #[test]
    fn only_a_window_made_for_a_tab_holds_it() {
        let mut windows = two();
        assert_eq!(windows.holder("a1"), None);
        let alone = WindowMemory {
            only_tab: true,
            ..showing("a", "a1")
        };
        windows.set(3, alone);
        assert_eq!(windows.holder("a1"), Some(3));
        windows.close(3, Instant::now());
        assert_eq!(windows.holder("a1"), None);
    }
}
