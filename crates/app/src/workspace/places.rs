//! Navigate Back and Forward: the panes that had the focus in this window, alone in their tab or not,
//! with the list of the tabs or Activity beside them.

use super::Workspace;
use super::rename::known_pane;
use crate::hosts::{self, HostId};
use dinorex_ui::Settings;
use gpui::{App, Context, Window};
use rex_client::{BlockId, Rex, SessionId};

const MOST: usize = 100;

#[derive(Clone, Debug, PartialEq)]
struct Place {
    host: HostId,
    session: SessionId,
    block: BlockId,
    is_zoomed: bool,
    /// The sidebar shows Activity.
    activity: bool,
}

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
        for place in &mut self.list {
            place.block = known_pane(rex, place.block.clone());
        }
    }
}

impl Workspace {
    /// Notes the pane that has the focus now.
    pub(crate) fn note_place(&mut self, is_active: bool, cx: &mut Context<Self>) {
        let Some(session) = self.session(cx) else {
            return;
        };
        let Some(tab) = self.tab(&session) else {
            return;
        };
        if let Some(block) = tab.focused_block.clone() {
            if is_active {
                self.core.update(cx, |core, _| core.visit(&block));
            }
            self.places.visit(Place {
                host: self.host(cx).clone(),
                session: session.id.clone(),
                is_zoomed: tab.is_zoomed(&block),
                activity: self.is_activity_in_sidebar(cx),
                block,
            });
        }
    }

    pub fn next_place(&self, forward: bool, cx: &App) -> Option<usize> {
        let settings = Settings::get(cx);
        let has_activity = settings.tab_activity && settings.toolbar_placement.is_sidebar();
        let exists = |place: &Place| {
            // A window that cannot leave its host has no place on another one.
            let host = hosts::get(&place.host, cx);
            let host = host.filter(|host| host.id == *self.host(cx) || self.can_change_host());
            let core = host.and_then(|host| host.core.as_ref());
            let session = core.and_then(|core| core.read(cx).state().session(&place.session));
            let tab = session.as_ref();
            let tab = tab.and_then(|session| session.window_of(&place.block));
            // Alone, a pane has no zoom.
            tab.is_some_and(|tab| !place.is_zoomed || tab.blocks().count() > 1)
                && (has_activity || !place.activity)
        };
        self.places.next(forward, exists)
    }

    pub fn navigate(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.next_place(forward, cx) {
            // What the other host showed last is no step.
            let places = std::mem::take(&mut self.places);
            let place = places.list[index].clone();
            let is_there = self.enter_host(&place.host, window, cx);
            self.places = places;
            if !is_there {
                return;
            }
            self.places.current = index;
            let (session, block) = (&place.session, &place.block);
            self.sidebar_activity = place.activity;
            self.go_to_pane(session, block, cx);
            let found = self.find(session, cx);
            let tab = found.as_ref().and_then(|found| found.window_of(block));
            if tab.is_some_and(|tab| tab.is_zoomed(block) != place.is_zoomed) {
                self.toggle_zoom(session, block, cx);
            }
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str) -> Place {
        Place {
            host: hosts::HERE,
            session: SessionId::new("s"),
            block: BlockId::new(name),
            is_zoomed: false,
            activity: false,
        }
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
