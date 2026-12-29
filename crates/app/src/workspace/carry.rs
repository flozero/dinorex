//! Taking tabs and panes to another place: what a drag, a menu or a key asks for. When the server
//! refuses, everything stays where it was.

use super::floating::tiles;
use super::rename::{known_pane, known_tab};
use super::{Workspace, panes::side};
use crate::drag::{self, Carried, Chip, Load, PaneSpot, Spot, Target};
use crate::windows;
use gpui::{App, Context, Pixels, Point, Window};
use rex_client::{
    Anchor, BlockId, Content, Made, Place, Rex, Session, SessionId, Toward, Window as Tab, WindowId,
};

/// A tab on its way to another session, and what was on screen before.
pub(super) struct Sent {
    tab: WindowId,
    to: SessionId,
    from: SessionId,
    shown: Option<WindowId>,
}

/// A share of a pane that autobalance then evens.
const HALF: f64 = 0.5;

impl Carried {
    /// The same with the ids of the server, once it has answered.
    fn known(self, rex: &Rex) -> Self {
        match self {
            Self::Tabs(session, tabs) => {
                let tabs = tabs.into_iter().map(|tab| known_tab(rex, tab));
                Self::Tabs(session, tabs.collect())
            }
            Self::Pane(session, pane) => Self::Pane(session, known_pane(rex, pane)),
        }
    }

    pub fn session(&self) -> &SessionId {
        let (Self::Tabs(session, _) | Self::Pane(session, _)) = self;
        session
    }
}

impl Workspace {
    /// The only pane of a tab is the tab.
    fn whole(&self, carried: Carried, cx: &App) -> Carried {
        let carried = carried.known(self.core.read(cx).rex());
        let Carried::Pane(id, pane) = &carried else {
            return carried;
        };
        let session = self.find(id, cx);
        let tab = session.as_ref().and_then(|session| session.window_of(pane));
        match tab {
            Some(tab) if tab.blocks().count() == 1 => {
                Carried::Tabs(id.clone(), vec![tab.id.clone()])
            }
            _ => carried,
        }
    }

    /// What a drag needs to carry these, pressed there.
    pub fn load(&self, carried: Carried, pressed_at: Point<Pixels>, cx: &Context<Self>) -> Load {
        Load {
            chip: self.chip(&carried, cx),
            carried,
            pressed_at,
            workspace: cx.weak_entity(),
            host: self.host(cx).clone(),
            click: None,
        }
    }

    /// The same for a tab, and for all the picked ones when it is one of them.
    pub fn load_tab(
        &self,
        session: &SessionId,
        tab: &WindowId,
        pressed_at: Point<Pixels>,
        cx: &Context<Self>,
    ) -> Load {
        let tabs = self.selection.around(tab, &self.tabs_of(session, cx));
        Load {
            click: Some((session.clone(), tab.clone())),
            ..self.load(Carried::Tabs(session.clone(), tabs), pressed_at, cx)
        }
    }

    fn chip(&self, carried: &Carried, cx: &App) -> Chip {
        let core = self.core.read(cx);
        let session = self.find(carried.session(), cx);
        let session = session.as_deref();
        let (tiles, title) = match carried {
            Carried::Pane(_, pane) => {
                let block = session
                    .and_then(|session| session.window_of(pane))
                    .and_then(|tab| tab.block(pane));
                block
                    .map(|block| {
                        (
                            vec![core.block_tile(block)],
                            core.block_title(block).plain(),
                        )
                    })
                    .unwrap_or_default()
            }
            Carried::Tabs(_, tabs) => {
                let tabs = tabs
                    .iter()
                    .filter_map(|id| Some(core.tab(session?.window(id)?)));
                let tabs: Vec<_> = tabs.collect();
                match tabs.as_slice() {
                    [tab] => (tab.tiles.clone(), tab.title.plain()),
                    _ => {
                        let first = tabs.iter().filter_map(|tab| tab.tiles.first().copied());
                        (first.collect(), format!("{} Tabs", tabs.len()))
                    }
                }
            }
        };
        Chip {
            tiles,
            title: title.into(),
        }
    }

    /// A drag is over a part of this window, that proposes these targets: the first one that can
    /// take what is carried is the one. `over` is the tab under the pointer.
    pub fn aim(
        &self,
        targets: impl IntoIterator<Item = Target>,
        over: Option<(SessionId, WindowId)>,
        cx: &mut Context<Self>,
    ) {
        let drag = drag::drag(cx);
        let Some(carried) = drag.read(cx).carried().cloned() else {
            return;
        };
        let mut targets = targets.into_iter();
        // The server of one host has nothing of another one.
        let is_ours = drag.read(cx).is_from(self.host(cx));
        let target = targets.find(|target| is_ours && self.takes(&carried, target, cx));
        let over = over.filter(|(_, tab)| !carried.has_tab(tab));
        let this = cx.entity();
        drag.update(cx, |drag, cx| drag.aim(target, over, &this, cx));
    }

    /// The same over a row of tabs. A pane can go into the tab under the pointer.
    pub fn aim_at_tabs(
        &self,
        session: &SessionId,
        tabs: &[WindowId],
        spot: Spot,
        cx: &mut Context<Self>,
    ) {
        let on = spot.on.map(|index| (session.clone(), tabs[index].clone()));
        let (into, moved) = match drag::drag(cx).read(cx).carried() {
            Some(Carried::Tabs(_, moved)) => (None, moved.clone()),
            _ => (on.clone(), Vec::new()),
        };
        let into = into.map(|(session, tab)| Target::Tab(session, tab));
        let before = drag::before_gap(tabs, spot.gap, &moved);
        let between = Target::Gap(session.clone(), before);
        self.aim(into.into_iter().chain([between]), on, cx);
    }

    /// Whether these things can go there. A tab cannot go into itself.
    fn takes(&self, carried: &Carried, target: &Target, cx: &App) -> bool {
        let carried = self.whole(carried.clone(), cx);
        let into = match target {
            Target::Gap(..) | Target::Session(_) | Target::Float(_) | Target::Here => return true,
            Target::Tab(_, tab) => Some(tab),
            Target::Panes(_) => self.tab.as_ref(),
        };
        let Some(into) = into else { return false };
        match &carried {
            Carried::Tabs(_, tabs) => !tabs.contains(into),
            // Among the panes of its own tab, it has other places to go.
            Carried::Pane(id, pane) => {
                let session = self.find(id, cx);
                let tab = session.as_ref().and_then(|session| session.window_of(pane));
                matches!(target, Target::Panes(_)) || tab.is_some_and(|tab| tab.id != *into)
            }
        }
    }

    /// What a drag has released in this window.
    pub fn land(
        &mut self,
        load: Load,
        target: Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if load.host != *self.host(cx) {
            return;
        }
        let carried = self.whole(load.carried, cx);
        let source = load.workspace.upgrade();
        let is_here = source.as_ref() == Some(&cx.entity());
        if !is_here {
            // From now on it is this window that follows the active tab.
            windows::used(self.id, cx);
            window.activate_window();
        }
        let moved = match (&carried, &target) {
            (Carried::Tabs(_, tabs), Target::Gap(..) | Target::Session(_)) => tabs.clone(),
            _ => Vec::new(),
        };
        match target {
            Target::Gap(session, before) => self.put_in_row(carried, &session, before, cx),
            Target::Session(session) => self.put_in_row(carried, &session, None, cx),
            Target::Tab(session, tab) => {
                let found = self.find(&session, cx);
                let place = found.and_then(|found| beside_focus(found.window(&tab)?));
                if let Some(place) = place {
                    self.put_in_panes(carried, &session, &place, cx);
                }
            }
            Target::Here => {}
            Target::Float(place) => {
                let found = self.session(cx);
                let tab = found.as_ref().and_then(|session| self.tab(session));
                if let (Carried::Pane(session, pane), Some(tab)) = (&carried, tab) {
                    self.float(session, tab, pane, place, cx);
                }
            }
            Target::Panes(PaneSpot::Swap(other)) => {
                if let Carried::Pane(session, pane) = carried {
                    self.core.update(cx, |core, cx| {
                        core.act(cx, |rex| rex.swap_blocks(&session, &pane, &other))
                    });
                }
            }
            Target::Panes(spot) => {
                let found = self.session(cx);
                let tab = found.as_ref().and_then(|session| self.tab(session));
                let place = tab.and_then(|tab| place_of(&spot, tab));
                if let (Some(found), Some(place)) = (&found, place) {
                    self.put_in_panes(carried, &found.id, &place, cx);
                }
            }
        }
        if let Some(source) = source.filter(|_| !is_here) {
            source.update(cx, |source, cx| source.show_other_than(&moved, cx));
        }
    }

    /// Puts these in a row of tabs. A pane becomes a tab.
    fn put_in_row(
        &mut self,
        carried: Carried,
        to: &SessionId,
        before: Option<WindowId>,
        cx: &mut Context<Self>,
    ) {
        let shown = self.core.update(cx, |core, cx| match &carried {
            Carried::Tabs(from, tabs) => {
                let moved = core.act(cx, |rex| {
                    rex.carry_windows(from, tabs, to, before.as_ref(), true)
                });
                moved.and(tabs.last().cloned())
            }
            Carried::Pane(from, pane) => core.pane_to_tab(from, pane, to, before.as_ref(), cx),
        });
        if let Some(tab) = shown {
            let from = carried.session().clone();
            if from != *to && self.session.as_ref() == Some(&from) {
                self.sent = Some(Sent {
                    tab: tab.clone(),
                    to: to.clone(),
                    from,
                    shown: self.tab.clone(),
                });
            }
            self.go_to(to, &tab, cx);
        }
    }

    /// Comes back when the other session has refused the tab.
    pub(super) fn follow_sent(&mut self, cx: &mut Context<Self>) {
        let Some(sent) = &self.sent else { return };
        let Some(to) = self.find(&sent.to, cx) else {
            self.sent = None;
            return;
        };
        let rex = self.core.read(cx).rex();
        let has_arrived = to.window(&known_tab(rex, sent.tab.clone())).is_some();
        if rex.made_window(&sent.tab) == Made::Waiting || (has_arrived && !to.settled) {
            return;
        }
        let Some(sent) = self.sent.take() else { return };
        if !has_arrived
            && self.session.as_ref() == Some(&sent.to)
            && let Some(tab) = &sent.shown
        {
            self.go_to(&sent.from, tab, cx);
        }
    }

    /// Puts these among the panes of a tab.
    fn put_in_panes(
        &mut self,
        carried: Carried,
        to: &SessionId,
        place: &Place,
        cx: &mut Context<Self>,
    ) {
        let done = self.core.update(cx, |core, cx| match &carried {
            Carried::Tabs(from, tabs) => {
                core.act(cx, |rex| rex.carry_windows_into(from, tabs, to, place))
            }
            Carried::Pane(from, pane) => core.act(cx, |rex| rex.carry_block(from, pane, to, place)),
        });
        let found = self.find(to, cx);
        let tab = found.and_then(|session| session.active_window.clone());
        if let (Some(()), Some(tab)) = (done, tab) {
            self.go_to(to, &tab, cx);
        }
    }

    /// What a drag has released where no window of ours is.
    pub fn land_outside(&mut self, load: Load, cx: &mut Context<Self>) {
        if load.host == *self.host(cx) {
            self.tear_off(load.carried, cx);
        }
    }

    /// Opens a window for each of these. This one goes on with the other tabs.
    pub fn tear_off(&mut self, carried: Carried, cx: &mut Context<Self>) {
        let shown = self.tab.clone();
        let (session, moved) = match self.whole(carried, cx) {
            Carried::Tabs(session, tabs) => (session, tabs),
            Carried::Pane(session, pane) => {
                let tab = self.core.update(cx, |core, cx| {
                    core.pane_to_tab(&session, &pane, &session, None, cx)
                });
                (session, tab.into_iter().collect())
            }
        };
        if moved.is_empty() {
            return;
        }
        self.selection.clear();
        let this = cx.entity();
        let host = self.host(cx).clone();
        cx.defer(move |cx| {
            for tab in &moved {
                match windows::holder(&host, tab, cx) {
                    Some(window) => windows::activate(window, cx),
                    None => windows::open_for(&host, &session, tab, cx),
                }
            }
            this.update(cx, |this, cx| {
                this.show_tab(shown, cx);
                this.show_other_than(&moved, cx);
            });
        });
    }

    /// Goes to the nearest other tab if one of these is on screen. The only tab of a session
    /// stays. A window made for one of these has nothing more to show.
    fn show_other_than(&mut self, moved: &[WindowId], cx: &mut Context<Self>) {
        let (Some(session), Some(shown)) = (self.session(cx), self.tab.clone()) else {
            return;
        };
        if self.only_tab && moved.contains(&shown) {
            return windows::close(self.id, cx);
        }
        if moved.contains(&shown)
            && let Some(other) = nearest_other(&session, &shown, moved)
        {
            self.show_tab(Some(other), cx);
            cx.notify();
        }
    }

    /// The picked tabs, or the current one, in a new window.
    pub fn tabs_to_new_window(&mut self, cx: &mut Context<Self>) {
        if let Some((session, tabs)) = self.current_tabs(cx) {
            self.tear_off(Carried::Tabs(session, tabs), cx);
        }
    }

    pub fn tab_to_new_window(&mut self, session: SessionId, tab: WindowId, cx: &mut Context<Self>) {
        self.tear_off(Carried::Tabs(session, vec![tab]), cx);
    }

    /// Gives a pane a tab of its own, after its tab.
    pub fn pane_to_new_tab(&mut self, session: &SessionId, pane: &BlockId, cx: &mut Context<Self>) {
        let Some(found) = self.find(session, cx) else {
            return;
        };
        let carried = self.whole(Carried::Pane(session.clone(), pane.clone()), cx);
        if let (Carried::Pane(..), Some(tab)) = (&carried, found.window_of(pane)) {
            let mut after = found.windows.iter().skip_while(|other| other.id != tab.id);
            let before = after.nth(1).map(|tab| tab.id.clone());
            self.put_in_row(carried, session, before, cx);
        }
    }

    /// The tabs of the menu that can become panes of the tab on screen.
    pub fn tabs_to_merge(&self, cx: &App) -> Option<(SessionId, Vec<WindowId>)> {
        let (session, mut tabs) = self.current_tabs(cx)?;
        tabs.retain(|tab| Some(tab) != self.tab.as_ref());
        (!tabs.is_empty()).then_some((session, tabs))
    }

    /// Makes the current tabs panes of the tab on screen.
    pub fn merge_tabs(&mut self, cx: &mut Context<Self>) {
        let Some((from, tabs)) = self.tabs_to_merge(cx) else {
            return;
        };
        let Some(to) = self.session(cx) else { return };
        if let Some(place) = self.tab(&to).and_then(beside_focus) {
            self.put_in_panes(Carried::Tabs(from, tabs), &to.id, &place, cx);
        }
    }

    /// Sends tabs to the end of another session, and follows them.
    pub fn send_tabs_to(
        &mut self,
        from: SessionId,
        tabs: Vec<WindowId>,
        to: &SessionId,
        cx: &mut Context<Self>,
    ) {
        if from != *to {
            self.put_in_row(Carried::Tabs(from, tabs), to, None, cx);
        }
    }

    /// Puts a pane beside the ones of another tab, and follows it.
    pub fn pane_into_tab(
        &mut self,
        from: SessionId,
        pane: BlockId,
        to: &SessionId,
        tab: &WindowId,
        cx: &mut Context<Self>,
    ) {
        let carried = self.whole(Carried::Pane(from, pane), cx);
        let found = self.find(to, cx);
        let place = found.and_then(|found| beside_focus(found.window(tab)?));
        if let Some(place) = place {
            self.put_in_panes(carried, to, &place, cx);
        }
    }
}

/// On the right of the pane that has the focus.
fn beside_focus(tab: &Tab) -> Option<Place> {
    let layout = tiles(tab).or_else(|| tab.floating().next_back()?.layout.as_ref())?;
    let blocks = layout.blocks();
    let focused = tab.focused_block.as_ref();
    let focused = focused.filter(|focused| blocks.contains(focused));
    let pane = focused.or(blocks.first().copied())?;
    place_of(&PaneSpot::Beside(pane.clone(), Toward::Right), tab)
}

fn place_of(spot: &PaneSpot, tab: &Tab) -> Option<Place> {
    let (anchor, toward) = match spot {
        PaneSpot::Swap(_) => return None,
        PaneSpot::Beside(pane, toward) => (Anchor::Block(pane.clone()), toward),
        PaneSpot::Along(toward) => match &tiles(tab)?.content {
            Content::Block(pane) => (Anchor::Block(pane.clone()), toward),
            Content::Split(all) => (Anchor::Split(all.id.clone()), toward),
        },
    };
    let (direction, side) = side(*toward);
    Some(Place {
        anchor,
        direction,
        side,
        ratio: HALF,
    })
}

/// The first tab after this one that stays, or else the last one before it.
fn nearest_other(session: &Session, tab: &WindowId, moved: &[WindowId]) -> Option<WindowId> {
    let ids: Vec<_> = session.windows.iter().map(|tab| &tab.id).collect();
    let place = ids.iter().position(|id| *id == tab)?;
    let (before, after) = ids.split_at(place);
    let stays = |id: &&&WindowId| !moved.contains(id);
    let found = after.iter().find(stays);
    let found = found.or_else(|| before.iter().rev().find(stays));
    found.map(|id| (*id).clone())
}
