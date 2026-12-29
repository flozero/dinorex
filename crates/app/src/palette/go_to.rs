//! Go to Anything: every session, tab and pane, with what its program does.

use super::{Choice, Content, Then};
use crate::windows;
use crate::workspace::Workspace;
use dinorex_ui::Icon;
use dinorex_ui::picker::{Item, Kind, Page, Section};
use gpui::{App, Context};
use rex_client::{BlockId, Session, SessionId, WindowId};
use std::sync::Arc;

pub const ID: &str = "go-to";

const SESSION: &str = "session:";
const TAB: &str = "tab:";
const PANE: &str = "pane:";

pub struct GoTo;

impl Content for GoTo {
    fn page(&self, workspace: &Workspace, cx: &App) -> Page {
        let sessions = &workspace.core().read(cx).state().sessions;
        let of_session = |session: &Arc<Session>| {
            let mut items = vec![session_item(session)];
            items.extend(tabs_of(session, true, workspace, cx));
            Section::titled(session.label.clone(), items)
        };
        let sections = sessions.iter().map(of_session).collect();
        let mut page = Page::new(ID, "Search sessions, tabs, and panes…", sections)
            .action("window", "Open in New Window", "ctrl-enter")
            .enter("Go");
        page.starts_on_checked = true;
        page
    }

    fn kind(&self) -> Kind {
        Kind::Switcher
    }

    fn choose(
        &mut self,
        choice: Choice,
        workspace: &mut Workspace,
        cx: &mut Context<Workspace>,
    ) -> Then {
        match choice {
            Choice::Item(item) => go(&item, workspace, cx),
            Choice::Action { item, .. } => open_in_window(&item, workspace, cx),
            Choice::Items(_) | Choice::Text(_) => Then::Stay,
        }
    }
}

fn session_item(session: &Session) -> Item {
    let tabs = match session.windows.len() {
        1 => "1 tab".to_owned(),
        count => format!("{count} tabs"),
    };
    Item::new(format!("{SESSION}{}", session.id), session.label.clone())
        .icon(Icon::Session)
        .detail(tabs)
        .keywords(format!("session {}", session.id))
}

/// The tabs of every session, for the palette.
pub fn tabs(workspace: &Workspace, cx: &App) -> Vec<Item> {
    if workspace.is_for_one_tab() {
        return Vec::new();
    }
    let sessions = &workspace.core().read(cx).state().sessions;
    let mut tabs = Vec::new();
    for session in sessions {
        tabs.extend(tabs_of(session, false, workspace, cx));
    }
    tabs
}

/// The tabs of a session. With `panes`, the panes of a tab that has several are after it.
fn tabs_of(session: &Session, panes: bool, workspace: &Workspace, cx: &App) -> Vec<Item> {
    let core = workspace.core().read(cx);
    let mut items = Vec::new();
    for window in &session.windows {
        let tab = core.tab(window);
        let is_shown = workspace.tab_id() == Some(&window.id);
        let has_panes = panes && window.blocks().count() > 1;
        let item = Item::new(format!("{TAB}{}", window.id), tab.title.plain())
            .keywords(format!("tab {} {}", session.label, window.id))
            // The pane that has the focus has the check.
            .checked(is_shown && !has_panes);
        let item = match tab.tiles.first() {
            Some(tile) => item.program(*tile),
            None => item,
        };
        let states = window.blocks().filter_map(|block| core.says(&block.id));
        let state = states.max();
        items.push(match state {
            Some(state) => item.detail(state.text),
            None => item,
        });
        for block in window.blocks().filter(|_| has_panes) {
            let title = core.block_title(block).plain();
            let is_focused = window.focused_block.as_ref() == Some(&block.id);
            let item = Item::new(format!("{PANE}{}", block.id), title)
                .program(core.block_tile(block))
                .subtitle(format!("Pane of {}", tab.title.text))
                .keywords(format!("pane {} {}", session.label, block.id))
                .checked(is_shown && is_focused);
            items.push(match core.says(&block.id) {
                Some(state) => item.detail(state.text),
                None => item,
            });
        }
    }
    items
}

/// Where an item is.
enum Found {
    Session(SessionId),
    Tab(SessionId, WindowId),
    Pane(SessionId, BlockId),
}

fn find(item: &str, workspace: &Workspace, cx: &App) -> Option<Found> {
    let sessions = &workspace.core().read(cx).state().sessions;
    if let Some(id) = item.strip_prefix(SESSION) {
        return Some(Found::Session(SessionId::new(id)));
    }
    if let Some(id) = item.strip_prefix(TAB).map(WindowId::new) {
        let session = sessions
            .iter()
            .find(|session| session.window(&id).is_some())?;
        return Some(Found::Tab(session.id.clone(), id));
    }
    let id = BlockId::new(item.strip_prefix(PANE)?);
    let session = sessions
        .iter()
        .find(|session| session.window_of(&id).is_some())?;
    Some(Found::Pane(session.id.clone(), id))
}

pub fn go(item: &str, workspace: &Workspace, cx: &App) -> Then {
    match find(item, workspace, cx) {
        Some(Found::Session(session)) => Then::act(move |w, _, cx| w.show_session(&session, cx)),
        Some(Found::Tab(session, tab)) => Then::act(move |w, _, cx| w.go_to(&session, &tab, cx)),
        Some(Found::Pane(session, pane)) => {
            Then::act(move |w, _, cx| w.go_to_pane(&session, &pane, cx))
        }
        None => Then::Refuse("It has just closed.".into()),
    }
}

/// A window for the session or the tab. A pane takes its tab with it.
fn open_in_window(item: &str, workspace: &Workspace, cx: &App) -> Then {
    let (session, tab) = match find(item, workspace, cx) {
        Some(Found::Session(session)) => {
            return Then::act(move |_, _, cx| {
                cx.defer(move |cx| windows::open_session(&session, cx))
            });
        }
        Some(Found::Tab(session, tab)) => (session, Some(tab)),
        Some(Found::Pane(session, pane)) => {
            let found = workspace.find(&session, cx);
            let tab = found.and_then(|found| Some(found.window_of(&pane)?.id.clone()));
            (session, tab)
        }
        None => return Then::Refuse("It has just closed.".into()),
    };
    match tab {
        Some(tab) => Then::act(move |w, _, cx| w.tab_to_new_window(session, tab, cx)),
        None => Then::Refuse("It has just closed.".into()),
    }
}
