//! Go to Anything: every session, tab and pane, with what its program does.

use super::{Choice, Content, Then};
use crate::core::{Core, Entry};
use crate::hosts::{self, HostId};
use crate::windows;
use crate::workspace::Workspace;
use dinorex_ui::Icon;
use dinorex_ui::picker::{Item, Kind, Page, Section};
use gpui::{App, Context};
use rex_client::{BlockId, Session, SessionId, Window, WindowId};
use std::sync::Arc;

pub const ID: &str = "go-to";

const SESSION: &str = "session:";
const TAB: &str = "tab:";
const PANE: &str = "pane:";

/// A part of the list, with a pill of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Sessions,
    Blocks,
    Activity,
}

impl Scope {
    const ALL: [(Self, &str); 3] = [
        (Self::Sessions, "Sessions"),
        (Self::Blocks, "Blocks"),
        (Self::Activity, "Activity"),
    ];
}

pub struct GoTo {
    scope: Scope,
    is_searching: bool,
}

impl GoTo {
    pub fn new(scope: Scope) -> Self {
        Self {
            scope,
            is_searching: false,
        }
    }

    /// The panes of each session. The sessions themselves are found by a search only.
    fn blocks(&self, workspace: &Workspace, cx: &App) -> Vec<Section> {
        let of_session = |(core, session): (&Core, Arc<Session>)| {
            let mut items = Vec::new();
            if self.is_searching {
                items.push(session_item(core, &session, workspace, cx));
            }
            items.extend(tabs_of(core, &session, true, workspace, cx));
            Section::titled(named(core, &session, cx), items)
        };
        recent_sessions(cx).into_iter().map(of_session).collect()
    }
}

impl Content for GoTo {
    fn page(&self, workspace: &Workspace, cx: &App) -> Page {
        let sections = match self.scope {
            Scope::Sessions => {
                let sessions = recent_sessions(cx);
                let items = sessions
                    .iter()
                    .map(|(core, session)| session_item(core, session, workspace, cx));
                vec![Section::new(items.collect())]
            }
            Scope::Blocks => self.blocks(workspace, cx),
            Scope::Activity => activity(workspace, cx),
        };
        let mut page = Page::new(ID, "Search sessions, tabs, and panes…", sections)
            .action("window", "Open in New Window", "ctrl-enter")
            .enter("Go");
        page.starts_on_checked = true;
        page.scopes = Scope::ALL.map(|(_, name)| name.into()).to_vec();
        page.scope = Scope::ALL
            .iter()
            .position(|(scope, _)| *scope == self.scope)
            .unwrap_or(0);
        if self.scope == Scope::Activity && !self.is_searching {
            page.empty = Some("No Activity".into());
        }
        page
    }

    fn kind(&self) -> Kind {
        Kind::Switcher
    }

    fn typed(&mut self, text: &str, _: &mut Workspace, _: &mut Context<Workspace>) {
        self.is_searching = !text.trim().is_empty();
    }

    fn show_scope(&mut self, scope: usize) {
        if let Some((scope, _)) = Scope::ALL.get(scope) {
            self.scope = *scope;
        }
    }

    fn choose(&mut self, choice: Choice, _: &mut Workspace, cx: &mut Context<Workspace>) -> Then {
        match choice {
            Choice::Item(item) => go(&item, cx),
            Choice::Action { item, .. } => open_in_window(&item),
            Choice::Items(_) | Choice::Text(_) => Then::Stay,
        }
    }
}

/// The sessions of every host, one host after the other. The session used last is the first.
fn recent_sessions(cx: &App) -> Vec<(&Core, Arc<Session>)> {
    let mut all = Vec::new();
    for core in hosts::cores(cx) {
        let core = core.read(cx);
        let mut sessions = core.state().sessions.clone();
        sessions
            .sort_by_key(|session| core.last_use(session.windows.iter().flat_map(Window::blocks)));
        all.extend(sessions.into_iter().map(|session| (core, session)));
    }
    all
}

/// The name of a session, with its host when there are several.
fn named(core: &Core, session: &Session, cx: &App) -> String {
    match hosts::name_among_others(core.host(), cx) {
        Some(host) => format!("{} · {host}", session.label),
        None => session.label.clone(),
    }
}

/// Whether the window shows this host.
fn is_shown(core: &Core, workspace: &Workspace, cx: &App) -> bool {
    core.host() == workspace.host(cx)
}

/// The tabs of a session, with the one used last first.
fn recent_tabs<'a>(core: &Core, session: &'a Session) -> Vec<&'a Window> {
    let mut tabs: Vec<_> = session.windows.iter().collect();
    tabs.sort_by_key(|tab| core.last_use(tab.blocks()));
    tabs
}

/// What the programs say, as in the list of the activity.
fn activity(workspace: &Workspace, cx: &App) -> Vec<Section> {
    let core = workspace.core().read(cx);
    let item = |entry: Entry| {
        let message = entry
            .report
            .as_ref()
            .and_then(|report| report.message.as_deref());
        let subtitle = match message {
            Some(message) => format!("{} · {message}", entry.session_name),
            None => entry.session_name.to_string(),
        };
        let item = Item::new(
            format!("{PANE}{}", core.unique(&entry.pane)),
            entry.title.plain(),
        )
        .program(entry.tile)
        .subtitle(subtitle)
        .marked(entry.badge.is_some());
        match core.says(&entry.pane) {
            Some(state) => item.detail(state.text),
            None => item,
        }
    };
    let groups = workspace.activity("", cx).into_iter();
    groups
        .map(|group| Section::titled(group.title, group.entries.into_iter().map(item).collect()))
        .collect()
}

pub fn session_item(core: &Core, session: &Session, workspace: &Workspace, cx: &App) -> Item {
    let is_shown = is_shown(core, workspace, cx) && workspace.session_id() == Some(&session.id);
    let tabs = match session.windows.len() {
        1 => "1 tab".to_owned(),
        count => format!("{count} tabs"),
    };
    let host = hosts::name_among_others(core.host(), cx).unwrap_or_default();
    let detail = match host.is_empty() {
        true => tabs,
        false => format!("{host} · {tabs}"),
    };
    let id = format!("{SESSION}{}", core.unique(&session.id));
    Item::new(id, session.label.clone())
        .icon(Icon::Session)
        .detail(detail)
        .keywords(format!("session {host} {}", session.id))
        .checked(is_shown)
        .marked(!is_shown && core.session_wants_attention(session))
}

/// The tabs of every session, for the palette.
pub fn tabs(workspace: &Workspace, cx: &App) -> Vec<Item> {
    if workspace.is_for_one_tab() {
        return Vec::new();
    }
    let mut tabs = Vec::new();
    for (core, session) in recent_sessions(cx) {
        tabs.extend(tabs_of(core, &session, false, workspace, cx));
    }
    tabs
}

/// The tabs of a session. With `panes`, the panes of a tab that has several are after it.
fn tabs_of(
    core: &Core,
    session: &Session,
    panes: bool,
    workspace: &Workspace,
    cx: &App,
) -> Vec<Item> {
    let is_current = is_shown(core, workspace, cx);
    let label = named(core, session, cx);
    let mut items = Vec::new();
    for window in recent_tabs(core, session) {
        let tab = core.tab(window);
        let is_shown = is_current && workspace.tab_id() == Some(&window.id);
        let has_panes = panes && window.blocks().count() > 1;
        let item = Item::new(
            format!("{TAB}{}", core.unique(&window.id)),
            tab.title.plain(),
        )
        .keywords(format!("tab {} {}", label, window.id))
        // The pane that has the focus has the check.
        .checked(is_shown && !has_panes)
        .marked(tab.badge.is_some());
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
            let item = Item::new(format!("{PANE}{}", core.unique(&block.id)), title)
                .program(core.block_tile(block))
                .subtitle(format!("Pane of {}", tab.title.text))
                .keywords(format!("pane {} {}", label, block.id))
                .checked(is_shown && is_focused)
                .marked(core.badge(&block.id).is_some());
            items.push(match core.says(&block.id) {
                Some(state) => item.detail(state.text),
                None => item,
            });
        }
    }
    items
}

/// Where an item is.
struct Found {
    host: HostId,
    session: SessionId,
    what: What,
}

enum What {
    Session,
    Tab(WindowId),
    Pane(BlockId),
}

fn find(item: &str, cx: &App) -> Option<Found> {
    let (kind, key) = item.split_once(':')?;
    let (host, id) = hosts::split(key);
    let sessions = &hosts::get(&host, cx)?
        .core
        .as_ref()?
        .read(cx)
        .state()
        .sessions;
    let mut sessions = sessions.iter();
    let (session, what) = match kind {
        "session" => {
            let id = SessionId::new(id);
            (sessions.find(|session| session.id == id)?, What::Session)
        }
        "tab" => {
            let id = WindowId::new(id);
            let session = sessions.find(|session| session.window(&id).is_some())?;
            (session, What::Tab(id))
        }
        "pane" => {
            let id = BlockId::new(id);
            let session = sessions.find(|session| session.window_of(&id).is_some())?;
            (session, What::Pane(id))
        }
        _ => return None,
    };
    Some(Found {
        host,
        session: session.id.clone(),
        what,
    })
}

/// The items of the activity, for the tests.
#[cfg(test)]
pub fn activity_items(workspace: &Workspace, cx: &App) -> Vec<String> {
    let items = activity(workspace, cx)
        .into_iter()
        .flat_map(|section| section.items);
    items.map(|item| item.id.to_string()).collect()
}

#[cfg(test)]
pub fn can_go(item: &str, cx: &App) -> bool {
    find(item, cx).is_some()
}

pub fn go(item: &str, cx: &App) -> Then {
    let Some(Found {
        host,
        session,
        what,
    }) = find(item, cx)
    else {
        return Then::Refuse("It has just closed.".into());
    };
    Then::act(move |w, window, cx| {
        w.on_host(&host, window, cx, move |w, _, cx| match what {
            What::Session => w.show_session(&session, cx),
            What::Tab(tab) => w.go_to(&session, &tab, cx),
            What::Pane(pane) => w.go_to_pane(&session, &pane, cx),
        });
    })
}

/// A window for the session or the tab. A pane takes its tab with it.
pub fn open_in_window(item: &str) -> Then {
    let item = item.to_owned();
    Then::act(move |w, window, cx| {
        let Some(found) = find(&item, cx) else {
            return;
        };
        let (host, session) = (found.host, found.session);
        if let What::Session = found.what {
            return cx.defer(move |cx| windows::open_session(&host, &session, cx));
        }
        w.on_host(&host, window, cx, move |w, _, cx| {
            let tab = match found.what {
                What::Tab(tab) => Some(tab),
                What::Pane(pane) => {
                    let found = w.find(&session, cx);
                    found.and_then(|found| Some(found.window_of(&pane)?.id.clone()))
                }
                What::Session => None,
            };
            if let Some(tab) = tab {
                w.tab_to_new_window(session, tab, cx);
            }
        });
    })
}
