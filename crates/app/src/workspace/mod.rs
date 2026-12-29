//! What one window shows: its session, the picked tabs, the name being changed, the open popup.
//!
//! The tab a session shows is `Session::active_window`. The server keeps it, and every client
//! of the session follows it.

mod arrange;
mod filter;
mod rename;
mod selection;

pub use filter::{Filter, matches};
pub use rename::Named;

use crate::core::Core;
use crate::memory::Memory;
use crate::menu::Menu;
use crate::session_popup::SessionPopup;
use dinorex_ui::{Settings, ToolbarPlacement, update_settings};
use gpui::{App, AppContext, Context, Entity, FocusHandle, Pixels, Point, Window, px};
use rename::Rename;
use rex_client::{BlockSpec, Session, SessionId, WindowId};
use selection::Selection;
use std::collections::BTreeSet;
use std::sync::Arc;

pub struct Workspace {
    core: Entity<Core>,
    focus: FocusHandle,
    session: Option<SessionId>,
    /// The sessions shown before, the last one at the end.
    recent: Vec<SessionId>,
    /// Whether the app had its chance to open a first session by itself.
    welcomed: bool,
    selection: Selection,
    /// The tab or session the open menu is about. Actions prefer it to the active tab.
    target: Option<Named>,
    rename: Option<Rename>,
    popup: Option<OpenPopup>,
    filter: Filter,
    collapsed: BTreeSet<String>,
    folded: bool,
    /// Where the tabs go when they leave the sidebar, and when they come back.
    bar: ToolbarPlacement,
    sidebar: ToolbarPlacement,
    remembered: Memory,
}

/// A popup stays a little after it is closed, to fade out.
pub struct OpenPopup {
    pub popup: Popup,
    pub closing: bool,
}

#[derive(Clone)]
pub enum Popup {
    Sessions(Entity<SessionPopup>),
    Menu(Entity<Menu>),
}

impl Workspace {
    pub fn new(core: Entity<Core>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let remembered = Memory::load();
        let placement = Settings::get(cx).toolbar_placement;
        cx.observe_in(&core, window, |this, _, window, cx| this.follow(window, cx))
            .detach();
        cx.observe_window_activation(window, |this, window, cx| this.follow(window, cx))
            .detach();
        let mut this = Self {
            core,
            focus: cx.focus_handle(),
            session: remembered.session.as_deref().map(SessionId::new),
            recent: Vec::new(),
            welcomed: false,
            selection: Selection::default(),
            target: None,
            rename: None,
            popup: None,
            filter: Filter::new(window, cx),
            collapsed: remembered.collapsed_sessions.clone(),
            folded: remembered.sidebar_folded,
            bar: match placement.is_sidebar() {
                true => ToolbarPlacement::Above,
                false => placement,
            },
            sidebar: match placement.is_sidebar() {
                true => placement,
                false => ToolbarPlacement::Left,
            },
            remembered,
        };
        this.take_focus(window, cx);
        this.follow(window, cx);
        this
    }

    pub fn core(&self) -> &Entity<Core> {
        &self.core
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// Gives the keyboard back to the panes.
    pub fn take_focus(&self, window: &mut Window, cx: &mut App) {
        self.focus.focus(window, cx);
    }

    pub fn session_id(&self) -> Option<&SessionId> {
        self.session.as_ref()
    }

    /// The session on screen.
    pub fn session(&self, cx: &App) -> Option<Arc<Session>> {
        self.find(self.session.as_ref()?, cx)
    }

    pub fn find(&self, id: &SessionId, cx: &App) -> Option<Arc<Session>> {
        self.core.read(cx).state().session(id).cloned()
    }

    pub fn is_connected(&self, cx: &App) -> bool {
        self.core.read(cx).state().is_connected()
    }

    pub fn is_picked(&self, id: &WindowId) -> bool {
        self.selection.contains(id)
    }

    /// Follows the server: sessions come and go, and results on screen are no longer news.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.core.read(cx).state().clone();
        self.recent.retain(|id| state.session(id).is_some());
        self.selection.retain(|id| {
            state
                .sessions
                .iter()
                .any(|session| session.window(id).is_some())
        });

        let gone = self
            .session
            .as_ref()
            .is_none_or(|id| state.session(id).is_none());
        if gone && state.is_connected() {
            let next = self.recent.pop();
            self.session = next.or_else(|| Some(state.sessions.first()?.id.clone()));
            if self.session.is_none() && !self.welcomed {
                self.new_session(None, cx);
            }
            self.welcomed = true;
        }

        let session = self.session.as_ref().and_then(|id| state.session(id));
        let title = match session.and_then(|session| Some((session, session.active()?))) {
            Some((session, tab)) => {
                if window.is_window_active() {
                    self.core.update(cx, |core, cx| core.show(tab, cx));
                }
                let title = self.core.read(cx).tab(tab).title.plain();
                format!("{title} – {}", session.label)
            }
            None => "dinorex".to_owned(),
        };
        window.set_window_title(&title);
        self.remember(cx);
        cx.notify();
    }

    pub fn show_session(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        if self.session.as_ref() == Some(id) {
            return;
        }
        if let Some(before) = self.session.replace(id.clone()) {
            self.recent.push(before);
        }
        self.recent.retain(|other| other != id);
        self.selection.clear();
        self.core.update(cx, |_, cx| cx.notify());
    }

    /// Shows a tab, whatever session it is in.
    pub fn go_to(&mut self, session: &SessionId, tab: &WindowId, cx: &mut Context<Self>) {
        self.selection.clear();
        self.show_session(session, cx);
        let is_active = |found: Arc<Session>| found.active_window.as_ref() == Some(tab);
        if self.find(session, cx).is_some_and(is_active) {
            return cx.notify();
        }
        self.core.update(cx, |core, cx| {
            core.act(cx, |rex| rex.focus_window(session, tab))
        });
    }

    /// Creates a session and shows it.
    pub fn new_session(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        let rex = self.core.read(cx).rex().clone();
        let created = rex.create_session(name.as_deref(), &BlockSpec::shell());
        cx.spawn(async move |this, cx| match created.await {
            // It fails only when the window has closed.
            Ok(id) => drop(this.update(cx, |this, cx| this.show_session(&id, cx))),
            Err(error) => eprintln!("dinorex: {error}"),
        })
        .detach();
    }

    pub fn new_tab(&mut self, session: &SessionId, cx: &mut Context<Self>) {
        self.selection.clear();
        self.show_session(session, cx);
        self.core.update(cx, |core, cx| core.new_tab(session, cx));
    }

    /// A click on a tab: alone it shows the tab, with Ctrl or Shift it picks several.
    pub fn click_tab(
        &mut self,
        session: &SessionId,
        tab: &WindowId,
        modifiers: gpui::Modifiers,
        cx: &mut Context<Self>,
    ) {
        let several = modifiers.control || modifiers.shift;
        let found = self.find(session, cx);
        let (true, true, Some(found)) = (several, self.session.as_ref() == Some(session), found)
        else {
            return self.go_to(session, tab, cx);
        };
        let active = found.active_window.as_ref();
        if modifiers.shift {
            let tabs: Vec<_> = found.windows.iter().map(|tab| tab.id.clone()).collect();
            self.selection.extend(tab, active, &tabs);
        } else {
            self.selection.toggle(tab, active);
        }
        cx.notify();
    }

    pub fn is_collapsed(&self, session: &SessionId) -> bool {
        self.collapsed.contains(session.as_str())
    }

    pub fn set_collapsed(&mut self, session: &SessionId, collapsed: bool, cx: &mut Context<Self>) {
        match collapsed {
            true => self.collapsed.insert(session.to_string()),
            false => self.collapsed.remove(session.as_str()),
        };
        self.remember(cx);
        cx.notify();
    }

    pub fn is_folded(&self) -> bool {
        self.folded
    }

    /// In a sidebar, folds it or opens it. With a bar, moves the tabs to a sidebar.
    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        if Settings::get(cx).toolbar_placement.is_sidebar() {
            self.folded = !self.folded;
            self.remember(cx);
            cx.notify();
        } else {
            self.toggle_placement(cx);
        }
    }

    pub fn open_sidebar(&mut self, cx: &mut Context<Self>) {
        self.folded = false;
        if !Settings::get(cx).toolbar_placement.is_sidebar() {
            self.toggle_placement(cx);
        }
        self.remember(cx);
        cx.notify();
    }

    /// Moves the tabs between the bar and the sidebar.
    pub fn toggle_placement(&mut self, cx: &mut Context<Self>) {
        let now = Settings::get(cx).toolbar_placement;
        let next = match now.is_sidebar() {
            true => {
                self.sidebar = now;
                self.bar
            }
            false => {
                self.bar = now;
                self.folded = false;
                self.sidebar
            }
        };
        update_settings(cx, |settings| settings.toolbar_placement = next);
        self.remember(cx);
    }

    pub fn set_sidebar_width(&mut self, width: Pixels, cx: &mut Context<Self>) {
        update_settings(cx, |settings| settings.sidebar_width = width);
    }

    /// Saves what the next run needs, when it has changed.
    pub fn remember(&mut self, cx: &mut Context<Self>) {
        let settings = Settings::get(cx);
        let memory = Memory {
            session: self.session.as_ref().map(ToString::to_string),
            collapsed_sessions: self.collapsed.clone(),
            tabs: Some(crate::options::placement_name(settings.toolbar_placement).to_owned()),
            sidebar_width: Some(settings.sidebar_width.into()),
            sidebar_folded: self.folded,
        };
        if memory == self.remembered {
            return;
        }
        self.remembered = memory.clone();
        cx.background_spawn(async move {
            if let Err(error) = memory.save() {
                eprintln!("dinorex: what it remembers is not saved: {error}");
            }
        })
        .detach();
    }

    pub fn popup(&self) -> Option<&OpenPopup> {
        self.popup.as_ref()
    }

    fn open_popup(&mut self, popup: Popup, cx: &mut Context<Self>) {
        self.popup = Some(OpenPopup {
            popup,
            closing: false,
        });
        cx.notify();
    }

    /// Opens the list of sessions under its button, or closes it.
    pub fn toggle_sessions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sessions_are_open() {
            return self.close_popup(window, cx);
        }
        let workspace = cx.entity();
        let popup = cx.new(|cx| SessionPopup::new(workspace, window, cx));
        self.open_popup(Popup::Sessions(popup), cx);
    }

    pub fn sessions_are_open(&self) -> bool {
        matches!(
            &self.popup,
            Some(OpenPopup {
                popup: Popup::Sessions(_),
                closing: false
            })
        )
    }

    /// Opens the menu of a tab or of a session.
    pub fn open_menu(
        &mut self,
        about: Named,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Named::Tab(_, tab) = &about
            && !self.selection.contains(tab)
        {
            self.selection.clear();
        }
        self.target = Some(about.clone());
        let workspace = cx.entity();
        let items = crate::menu::items(&about, self, cx);
        let menu = cx.new(|cx| Menu::new(workspace, items, position, window, cx));
        self.open_popup(Popup::Menu(menu), cx);
    }

    pub fn close_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.target = None;
        let Some(open) = &mut self.popup else { return };
        if open.closing {
            return;
        }
        open.closing = true;
        if self.rename.is_none() {
            self.take_focus(window, cx);
        }
        cx.notify();
    }

    /// The popup has faded out.
    pub fn drop_popup(&mut self) {
        self.popup.take_if(|open| open.closing);
    }
}

/// The narrowest and widest sidebar. It never takes more than 60 % of the window.
pub fn clamp_sidebar(width: Pixels, window: Pixels) -> Pixels {
    const NARROWEST: Pixels = px(227.);
    const WIDEST: Pixels = px(480.);
    width.min(WIDEST).min(window * 0.6).max(NARROWEST)
}
