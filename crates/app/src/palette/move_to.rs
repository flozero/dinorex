//! Move Pane to Tab, and Move Tab to Session.

use super::{Choice, Content, Then};
use crate::workspace::Workspace;
use dinorex_ui::Icon;
use dinorex_ui::picker::{Item, Page, Section};
use gpui::{App, Context};
use rex_client::{BlockId, SessionId, WindowId};

const NEW: &str = "new";

pub struct PaneToTab {
    session: SessionId,
    pane: BlockId,
}

impl PaneToTab {
    /// About the current pane.
    pub fn new(workspace: &Workspace, cx: &App) -> Option<Self> {
        let (session, pane) = workspace.current_pane(cx)?;
        Some(Self { session, pane })
    }
}

impl Content for PaneToTab {
    fn page(&self, workspace: &Workspace, cx: &App) -> Page {
        let core = workspace.core().read(cx);
        let own = workspace.find(&self.session, cx);
        let own = own.as_ref().and_then(|own| own.window_of(&self.pane));
        let is_alone = own.is_some_and(|tab| tab.blocks().count() == 1);
        let new = Item::new(NEW, "New Tab").icon(Icon::Plus);
        let new = match is_alone {
            true => new.disabled("The pane has a tab of its own already."),
            false => new,
        };
        let mut sections = vec![Section::new(vec![new])];
        for session in &core.state().sessions {
            let others = session.windows.iter();
            let others = others.filter(|tab| Some(&tab.id) != own.map(|own| &own.id));
            let item = |window: &rex_client::Window| {
                let tab = core.tab(window);
                let item = Item::new(window.id.to_string(), tab.title.plain())
                    .keywords(session.label.clone());
                match tab.tiles.first() {
                    Some(tile) => item.program(*tile),
                    None => item,
                }
            };
            let items = others.map(item).collect();
            sections.push(Section::titled(session.label.clone(), items));
        }
        Page::new("pane-to-tab", "Search tabs…", sections).titled("Move Pane to")
    }

    fn choose(
        &mut self,
        choice: Choice,
        workspace: &mut Workspace,
        cx: &mut Context<Workspace>,
    ) -> Then {
        let Choice::Item(item) = choice else {
            return Then::Stay;
        };
        let (from, pane) = (self.session.clone(), self.pane.clone());
        if item == NEW {
            return Then::act(move |w, _, cx| w.pane_to_new_tab(&from, &pane, cx));
        }
        let tab = WindowId::new(&item);
        let sessions = &workspace.core().read(cx).state().sessions;
        let mut sessions = sessions.iter();
        let Some(to) = sessions.find(|session| session.window(&tab).is_some()) else {
            return Then::Refuse("The tab has just closed.".into());
        };
        let to = to.id.clone();
        Then::act(move |w, _, cx| w.pane_into_tab(from, pane, &to, &tab, cx))
    }
}

/// About the current tab, and the ones picked with it.
pub struct TabToSession {
    from: SessionId,
    tabs: Vec<WindowId>,
}

impl TabToSession {
    pub fn new(workspace: &Workspace, cx: &App) -> Option<Self> {
        let (from, tabs) = workspace.current_tabs(cx)?;
        Some(Self { from, tabs })
    }
}

impl Content for TabToSession {
    fn page(&self, workspace: &Workspace, cx: &App) -> Page {
        let sessions = &workspace.core().read(cx).state().sessions;
        let others = sessions.iter().filter(|session| session.id != self.from);
        let item = |session: &std::sync::Arc<rex_client::Session>| {
            Item::new(session.id.to_string(), session.label.clone()).icon(Icon::Session)
        };
        let sections = vec![Section::new(others.map(item).collect())];
        let title = match self.tabs.len() {
            1 => "Move Tab to".to_owned(),
            count => format!("Move {count} Tabs to"),
        };
        Page::new("tab-to-session", "Search sessions…", sections).titled(title)
    }

    fn choose(&mut self, choice: Choice, _: &mut Workspace, _: &mut Context<Workspace>) -> Then {
        let Choice::Item(item) = choice else {
            return Then::Stay;
        };
        let (from, tabs) = (self.from.clone(), self.tabs.clone());
        let to = SessionId::new(&item);
        Then::act(move |w, _, cx| w.send_tabs_to(from, tabs, &to, cx))
    }
}
