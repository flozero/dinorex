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
    /// The windows of the last run, or the ones that the user has hidden, while none is open.
    waiting: Vec<WindowMemory>,
}

impl<Id> Default for WindowList<Id> {
    fn default() -> Self {
        Self {
            open: Vec::new(),
            closed: Vec::new(),
            waiting: Vec::new(),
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
            if !memory.quick {
                self.closed.push((now, memory));
            }
        }
    }

    /// All but the panel of the Quick Terminal.
    pub fn normal(&self) -> impl DoubleEndedIterator<Item = &(Id, WindowMemory)> {
        self.open.iter().filter(|(_, memory)| !memory.quick)
    }

    /// The user leaves this window: the one before it is the one used last.
    pub fn left(&mut self, id: Id) {
        if let Some(place) = self.place(id) {
            let window = self.open.remove(place);
            self.open.insert(0, window);
        }
    }

    /// The window used last. It can be the panel of the Quick Terminal.
    pub fn last(&self) -> Option<Id> {
        self.open.last().map(|(id, _)| *id)
    }

    pub fn last_normal(&self) -> Option<Id> {
        self.normal().next_back().map(|(id, _)| *id)
    }

    /// The window used last that can show any tab.
    pub fn last_with_tabs(&self) -> Option<Id> {
        let mut newest_first = self.normal().rev();
        let found = newest_first.find(|(_, memory)| !memory.only_tab);
        found.map(|(id, _)| *id)
    }

    /// The window used last that shows this host. It can be the panel of the Quick Terminal.
    pub fn last_on(&self, host: &str) -> Option<Id> {
        let mut newest_first = self.open.iter().rev();
        let found = newest_first.find(|(_, memory)| memory.is_on(host));
        found.map(|(id, _)| *id)
    }

    /// Where a tab of this session belongs, when it is not in any window with tabs: the window
    /// made for it, or the panel of the Quick Terminal.
    pub fn home(&self, host: &str, session: &str, tab: Option<&str>) -> Option<Id> {
        tab.and_then(|tab| self.holder(host, tab)).or_else(|| {
            let quick = self.quick()?;
            let memory = self.memory(quick)?;
            let shows = memory.is_on(host) && memory.session.as_deref() == Some(session);
            shows.then_some(quick)
        })
    }

    /// The panel of the Quick Terminal.
    pub fn quick(&self) -> Option<Id> {
        let mut windows = self.open.iter();
        let quick = windows.find(|(_, memory)| memory.quick);
        quick.map(|(id, _)| *id)
    }

    /// Keeps these windows for later.
    pub fn wait(&mut self, windows: Vec<WindowMemory>) {
        self.waiting = windows;
    }

    pub fn take_waiting(&mut self) -> Vec<WindowMemory> {
        std::mem::take(&mut self.waiting)
    }

    pub fn has_waiting(&self) -> bool {
        !self.waiting.is_empty()
    }

    pub fn memory(&self, id: Id) -> Option<&WindowMemory> {
        self.place(id).map(|place| &self.open[place].1)
    }

    /// Whether it is the window used last among the ones that show this session. The tab of the
    /// session on the server is the tab of that window.
    pub fn leads(&self, id: Id, host: &str, session: &str) -> bool {
        let mut newest_first = self.open.iter().rev();
        let shows = |memory: &WindowMemory| {
            memory.is_on(host) && memory.session.as_deref() == Some(session)
        };
        newest_first
            .find(|(_, memory)| shows(memory))
            .is_none_or(|(other, _)| *other == id)
    }

    /// The window made for this tab, or the panel of the Quick Terminal when it shows it.
    pub fn holder(&self, host: &str, tab: &str) -> Option<Id> {
        let mut windows = self.open.iter();
        let is_for = |memory: &WindowMemory| {
            let is_alone = memory.only_tab || memory.quick;
            is_alone && memory.is_on(host) && memory.tab.as_deref() == Some(tab)
        };
        windows
            .find(|(_, memory)| is_for(memory))
            .map(|(id, _)| *id)
    }

    pub fn count(&self) -> usize {
        self.normal().count()
    }

    pub fn shows_host(&self, host: &str) -> bool {
        self.open.iter().any(|(_, memory)| memory.is_on(host))
    }

    /// Whether a window shows this tab.
    pub fn shows(&self, host: &str, tab: &str) -> bool {
        let mut windows = self.open.iter().filter(|(_, memory)| memory.is_on(host));
        windows.any(|(_, memory)| memory.tab.as_deref() == Some(tab))
    }

    pub fn shows_session(&self, host: &str, session: &str) -> bool {
        let mut windows = self.open.iter().filter(|(_, memory)| memory.is_on(host));
        windows.any(|(_, memory)| memory.session.as_deref() == Some(session))
    }

    /// The windows to open at the next start.
    pub fn to_restore(&self) -> Vec<WindowMemory> {
        let open: Vec<_> = self.normal().map(|(_, memory)| memory.clone()).collect();
        if !open.is_empty() {
            return open;
        }
        if !self.waiting.is_empty() {
            return self.waiting.clone();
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
        assert!(windows.leads(2, "here", "a") && !windows.leads(1, "here", "a"));
        windows.used(1);
        assert!(windows.leads(1, "here", "a") && !windows.leads(2, "here", "a"));
        assert_eq!(windows.last(), Some(1));
        windows.set(1, showing("b", "b1"));
        assert!(windows.leads(1, "here", "b") && windows.leads(2, "here", "a"));
        assert!(windows.shows("here", "a2") && !windows.shows("here", "a1"));
    }

    #[test]
    fn two_hosts_can_have_the_same_ids() {
        let mut windows = two();
        let far = WindowMemory {
            host: Some("far".to_owned()),
            only_tab: true,
            ..showing("a", "a1")
        };
        windows.set(3, far);
        assert!(windows.leads(3, "far", "a") && windows.leads(2, "here", "a"));
        assert_eq!(windows.holder("here", "a1"), None);
        assert_eq!(windows.holder("far", "a1"), Some(3));
        assert!(windows.shows("far", "a1") && !windows.shows("far", "a2"));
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
        assert_eq!(windows.holder("here", "a1"), None);
        let alone = WindowMemory {
            only_tab: true,
            ..showing("a", "a1")
        };
        windows.set(3, alone);
        assert_eq!(windows.holder("here", "a1"), Some(3));
        assert_eq!(windows.last(), Some(3));
        assert_eq!(windows.last_with_tabs(), Some(2));
        assert_eq!(windows.home("here", "a", Some("a1")), Some(3));
        assert_eq!(windows.home("here", "a", Some("a2")), None);
        windows.close(3, Instant::now());
        assert_eq!(windows.holder("here", "a1"), None);
    }

    #[test]
    fn the_quick_terminal_is_not_a_window_to_open_again() {
        let quick = WindowMemory {
            quick: true,
            ..showing("q", "q1")
        };
        let mut windows = WindowList::default();
        windows.wait(vec![showing("a", "a1")]);
        windows.set(1, quick);
        assert_eq!((windows.last_normal(), windows.last()), (None, Some(1)));
        assert_eq!(
            (windows.count(), windows.holder("here", "q1")),
            (0, Some(1))
        );
        assert_eq!(windows.home("here", "q", Some("q2")), Some(1));
        assert_eq!(windows.home("here", "a", Some("a1")), None);
        windows.close(1, Instant::now());
        assert_eq!(windows.to_restore(), [showing("a", "a1")]);

        assert_eq!(windows.take_waiting(), [showing("a", "a1")]);
        assert_eq!(windows.to_restore(), []);
    }

    #[test]
    fn the_quick_terminal_counts_while_the_user_is_in_it() {
        let mut windows = two();
        let quick = WindowMemory {
            quick: true,
            ..showing("q", "q1")
        };
        windows.set(3, quick);
        assert_eq!(windows.last(), Some(3));
        windows.left(3);
        assert_eq!((windows.last(), windows.quick()), (Some(2), Some(3)));
        windows.used(3);
        assert_eq!(windows.last(), Some(3));
        windows.used(1);
        assert_eq!(windows.last(), Some(1));
    }
}
