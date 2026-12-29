//! Navigate Back and Forward: the panes that had the focus in this window.

use super::Workspace;
use super::rename::known_pane;
use gpui::{App, Context};
use rex_client::{BlockId, Rex, SessionId};

const MOST: usize = 100;

type Place = (SessionId, BlockId);

/// The places in order. One of them is the current one.
#[derive(Debug, Default)]
pub struct Places {
    list: Vec<Place>,
    current: usize,
}

impl Places {
    /// The focus is there now. After a step back, a new place forgets the ones that were forward.
    fn visit(&mut self, place: Place) {
        if self.list.get(self.current) == Some(&place) {
            return;
        }
        self.list.truncate(self.current + 1);
        self.list.push(place);
        if self.list.len() > MOST {
            self.list.remove(0);
        }
        self.current = self.list.len() - 1;
    }

    /// The next place that is still there.
    fn next(&self, forward: bool, exists: impl Fn(&Place) -> bool) -> Option<usize> {
        // The same pane twice in a row, once what was between is gone, is no step.
        let current = self.list.get(self.current)?;
        let is_step = |index: &usize| self.list[*index] != *current && exists(&self.list[*index]);
        match forward {
            true => (self.current + 1..self.list.len()).find(is_step),
            false => (0..self.current).rev().find(is_step),
        }
    }

    pub fn know(&mut self, rex: &Rex) {
        for (_, block) in &mut self.list {
            *block = known_pane(rex, block.clone());
        }
    }
}

impl Workspace {
    /// Notes the pane that has the focus now.
    pub(super) fn note_place(&mut self, is_active: bool, cx: &mut Context<Self>) {
        let Some(session) = self.session(cx) else {
            return;
        };
        let focused = self.tab(&session).and_then(|tab| tab.focused_block.clone());
        if let Some(block) = focused {
            if is_active {
                self.core.update(cx, |core, _| core.visit(&block));
            }
            self.places.visit((session.id.clone(), block));
        }
    }

    pub fn next_place(&self, forward: bool, cx: &App) -> Option<usize> {
        let exists = |(session, block): &Place| {
            let session = self.find(session, cx);
            session.is_some_and(|session| session.window_of(block).is_some())
        };
        self.places.next(forward, exists)
    }

    pub fn navigate(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(index) = self.next_place(forward, cx) {
            self.places.current = index;
            let (session, block) = self.places.list[index].clone();
            self.go_to_pane(&session, &block, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str) -> Place {
        (SessionId::new("s"), BlockId::new(name))
    }

    fn visited(names: &str) -> Places {
        let mut places = Places::default();
        for name in names.split(' ') {
            places.visit(place(name));
        }
        places
    }

    #[test]
    fn a_new_place_forgets_the_ones_forward() {
        let mut places = visited("a b b c");
        assert_eq!(places.list.len(), 3);
        places.current = places.next(false, |_| true).unwrap();
        assert_eq!(places.next(true, |_| true), Some(2));
        places.visit(place("d"));
        assert_eq!(places.next(true, |_| true), None);
        assert_eq!(places.next(false, |_| true), Some(1));
    }

    #[test]
    fn closed_panes_are_skipped() {
        let places = visited("a b c b");
        let without = |gone: &'static str| move |other: &Place| *other != place(gone);
        assert_eq!(places.next(false, without("c")), Some(0));
        assert_eq!(places.next(false, |_| false), None);
        assert_eq!(Places::default().next(false, |_| true), None);
    }
}
