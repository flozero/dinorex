//! What one window shows: its session, the picked tabs, the name being changed, the open popup.
//!
//! The tab a session shows is `Session::active_window`. The server keeps it, and every client
//! of the session follows it.

mod arrange;
mod filter;
mod panes;
mod placement;
mod popup;
mod rename;
mod selection;

pub use filter::{Filter, matches};
pub use placement::clamp_sidebar;
pub use popup::{OpenPopup, Popup};
pub use rename::Named;

use crate::core::Core;
use crate::memory::Memory;
use dinorex_ui::{Settings, ToolbarPlacement};
use gpui::{App, AppContext, Context, Entity, FocusHandle, Pixels, Size, Window};
use panes::Splits;
use rename::Rename;
use rex_client::{BlockSpec, Session, SessionId, WindowId};
use selection::Selection;
use std::collections::BTreeSet;
use std::sync::Arc;

pub struct Workspace {
    core: Entity<Core>,
    focus: FocusHandle,
    /// The terminal of the focused pane, if there is one on screen.
    keyboard: Option<FocusHandle>,
    session: Option<SessionId>,
    /// A session created here, to show as soon as the state has it.
    awaited: Option<SessionId>,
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
    /// The room for the panes, set when they are drawn.
    pub pane_area: Size<Pixels>,
    splits: Splits,
    /// A key that must act only once is still down.
    held: bool,
    remembered: Memory,
}

impl Workspace {
    pub fn new(core: Entity<Core>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let remembered = Memory::load();
        let placement = Settings::get(cx).toolbar_placement;
        cx.observe_in(&core, window, |this, _, window, cx| this.follow(window, cx))
            .detach();
        cx.observe_window_activation(window, |this, window, cx| {
            // The release of a key goes to the window that is active then.
            this.held = false;
            this.follow(window, cx);
        })
        .detach();
        let mut this = Self {
            core,
            focus: cx.focus_handle(),
            keyboard: None,
            session: remembered.session.as_deref().map(SessionId::new),
            awaited: None,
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
            pane_area: Size::default(),
            splits: Splits::default(),
            held: false,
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
        let focus = self.keyboard.as_ref().unwrap_or(&self.focus);
        focus.focus(window, cx);
    }

    /// The keys go to this terminal from now on, unless the user is writing somewhere else.
    pub fn set_keyboard(
        &mut self,
        keyboard: Option<FocusHandle>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if self.keyboard == keyboard {
            return;
        }
        let before = std::mem::replace(&mut self.keyboard, keyboard);
        let free = window
            .focused(cx)
            .is_none_or(|focused| focused == self.focus || Some(focused) == before);
        if free {
            self.take_focus(window, cx);
        }
    }

    /// Notes that a key which must act once is down. True when it was already.
    pub fn hold_key(&mut self) -> bool {
        std::mem::replace(&mut self.held, true)
    }

    pub fn release_key(&mut self) {
        self.held = false;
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

        if let Some(id) = self.awaited.take_if(|id| state.session(id).is_some()) {
            self.show_session(&id, cx);
        }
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
        self.balance_new_panes(cx);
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
            Ok(id) => drop(this.update(cx, |this, cx| {
                this.awaited = Some(id);
                // Notified by the core, the workspace looks at the state again.
                this.core.update(cx, |_, cx| cx.notify());
            })),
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
}
