//! What one window shows: its session and tab, the picked tabs, the name being changed, the open
//! popup.
//!
//! The server keeps the active tab of each session, `Session::active_window`, and every client
//! follows it. When several windows show a session, only the one used last does: the others keep
//! their own tab.

mod arrange;
mod carry;
mod close;
mod filter;
mod floating;
mod held_key;
mod host;
mod keys;
mod only_tab;
mod panes;
mod placement;
mod places;
mod popup;
mod quick;
mod rename;
mod selection;

pub use close::Closing;
pub use filter::{Filter, matches};
pub use panes::side;
pub use placement::clamp_sidebar;
pub use popup::{OpenPopup, Popup};
pub use rename::Named;

use crate::activity::ActivityPopup;
use crate::core::Core;
use crate::failure;
use crate::hints::Hints;
use crate::hosts::{self, HostFilter, HostId};
use crate::hover_card::HoverCard;
use crate::keymap::{self, Keys};
use crate::palette::{Openers, Palette};
use crate::prompts;
use crate::reveal::Reveal;
use crate::rex_link::Waiting;
use crate::settings::Panel;
use crate::swipe::Swipe;
use crate::welcome;
use crate::windows::{self, WindowMemory};
use carry::Sent;
use dinorex_term_view::TerminalView;
use dinorex_ui::{Notice, NoticeArea, Settings, Target, ToolbarPlacement};
use gpui::{
    App, AppContext, Context, Entity, FocusHandle, Focusable, Pixels, Size, Subscription, Task,
    WeakEntity, Window,
};
use held_key::HeldKey;
pub use rename::known_tab;
use rex_client::{BlockId, BlockSpec, Made, Server, Session, SessionId, Window as Tab, WindowId};
use selection::Selection;
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

pub struct Workspace {
    /// The host on screen.
    core: Entity<Core>,
    _core: Subscription,
    /// The other hosts that were on screen.
    left: HashMap<HostId, host::Left>,
    focus: FocusHandle,
    /// The terminal of the focused pane, if there is one on screen.
    keyboard: Option<FocusHandle>,
    session: Option<SessionId>,
    tab: Option<WindowId>,
    /// A session created here, or a tab reopened here, to show as soon as the state has it.
    awaited: Option<(SessionId, Option<WindowId>)>,
    /// A link to follow once the server is there.
    pub(crate) linked: Option<Waiting>,
    /// The last tab sent to another session, until the server has answered.
    sent: Option<Sent>,
    /// As the last connection told it. Each connection makes a new one.
    server: Option<Arc<Server>>,
    /// The sessions shown before, the last one at the end.
    recent: Vec<SessionId>,
    selection: Selection,
    /// Whether the tab clicked last was on screen before the click.
    clicked_shown: bool,
    /// What the open menu is about, or what a script has named. Actions prefer it to what is on
    /// screen.
    target: Option<Named>,
    /// The same for a host.
    menu_host: Option<HostId>,
    popup: Option<OpenPopup>,
    pub(crate) activity_popup: Option<Entity<ActivityPopup>>,
    /// The popup fades out.
    pub(crate) activity_closes: bool,
    /// The sidebar shows the activity in place of the tabs.
    pub(crate) sidebar_activity: bool,
    /// The sidebar leaves out the hosts that the window does not show.
    pub(crate) host_filter: HostFilter,
    pub(crate) swipe: Swipe,
    pub(crate) hover_card: HoverCard,
    pub(crate) palette: Option<Palette>,
    pub openers: Openers,
    pub(crate) panel: Panel,
    pub toolbar: Reveal,
    /// Of the focused pane.
    pub pane_header: Reveal,
    /// What the question on screen is about, and where its button is.
    asked: Option<(Named, Target)>,
    /// Finds out whether a close needs a question.
    asking: Option<Task<()>>,
    notices: Entity<NoticeArea>,
    /// What the notice with the Undo button is about. See `Core::last_close`.
    undoable: Option<(Entity<Core>, Instant)>,
    floating: floating::Floating,
    filter: Filter,
    collapsed: BTreeSet<String>,
    folded: bool,
    /// See `WindowMemory::only_tab`.
    only_tab: bool,
    quick: Option<quick::Quick>,
    /// Where the tabs go when they leave the sidebar, and when they come back.
    bar: ToolbarPlacement,
    sidebar: ToolbarPlacement,
    /// Toggle Sidebar has moved the tabs there.
    sidebar_is_for_now: bool,
    /// The room for the panes, set when they are drawn.
    pub pane_area: Size<Pixels>,
    keys: Keys,
    held_key: Option<HeldKey>,
    /// The terminals of the panes that were on screen once.
    terminals: Vec<WeakEntity<TerminalView>>,
    /// The mode of the shortcuts keeps the input methods out of the terminals.
    ignores_text: bool,
    pub(crate) hints: Hints,
    places: places::Places,
    /// The panes that the user sees, until the window is behind another one.
    visited: Vec<BlockId>,
    /// The window it is in.
    pub(crate) id: gpui::WindowId,
    fullscreen: bool,
    remembered: WindowMemory,
}

use quick::in_a_window;

impl Workspace {
    pub fn new(
        core: Entity<Core>,
        remembered: WindowMemory,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placement = Settings::get(cx).toolbar_placement;
        let observed = Self::observe_core(&core, window, cx);
        let hosts = hosts::shared(cx).clone();
        cx.observe_in(&hosts, window, |this, _, window, cx| {
            this.follow_hosts(window, cx)
        })
        .detach();
        cx.observe_window_activation(window, |this, window, cx| {
            this.stop_sequence(cx);
            this.forget_tab_keys(cx);
            if window.is_window_active() {
                this.come_back(cx);
            }
            this.follow(window, cx);
        })
        .detach();
        cx.observe_window_bounds(window, |this, window, cx| {
            this.fullscreen = window.is_fullscreen();
            this.remember(cx);
        })
        .detach();
        let shortcuts = keymap::shared(cx).clone();
        cx.observe_in(&shortcuts, window, |this, _, window, cx| {
            this.follow_shortcuts(cx);
            this.follow_palette(window, cx);
        })
        .detach();
        let questions = prompts::shared(cx).clone();
        cx.observe_in(&questions, window, |this, _, window, cx| {
            this.follow_questions(window, cx)
        })
        .detach();
        cx.on_release(|this, cx| {
            this.stop_trying(cx);
            this.leave_questions(cx);
        })
        .detach();
        let shortcut = crate::actions::shortcut("client.notice.dismiss", cx);
        let id = window.window_handle().window_id();
        windows::set(id, remembered.clone(), cx);
        let mut this = Self {
            core,
            _core: observed,
            left: HashMap::new(),
            focus: cx.focus_handle(),
            keyboard: None,
            session: remembered.session.as_deref().map(SessionId::new),
            tab: remembered.tab.as_deref().map(WindowId::new),
            awaited: None,
            linked: None,
            sent: None,
            server: None,
            recent: Vec::new(),
            selection: Selection::default(),
            clicked_shown: false,
            target: None,
            menu_host: None,
            popup: None,
            activity_popup: None,
            activity_closes: false,
            sidebar_activity: false,
            host_filter: remembered.host_filter.clone(),
            swipe: Swipe::default(),
            hover_card: HoverCard::default(),
            palette: None,
            openers: Openers::default(),
            panel: Panel::default(),
            toolbar: Reveal::default(),
            pane_header: Reveal::default(),
            asked: None,
            asking: None,
            notices: cx.new(|_| NoticeArea::new(shortcut)),
            undoable: None,
            floating: floating::Floating::default(),
            filter: Filter::new(window, cx),
            collapsed: remembered.collapsed_sessions.clone(),
            folded: remembered.sidebar_folded,
            only_tab: remembered.only_tab,
            quick: remembered.quick.then(quick::Quick::default),
            bar: match placement.is_sidebar() {
                true => ToolbarPlacement::Above,
                false => placement,
            },
            sidebar: match placement.is_sidebar() {
                true => placement,
                false => ToolbarPlacement::Left,
            },
            sidebar_is_for_now: false,
            pane_area: Size::default(),
            keys: Keys::default(),
            held_key: None,
            terminals: Vec::new(),
            ignores_text: false,
            hints: Hints::default(),
            places: places::Places::default(),
            visited: Vec::new(),
            id,
            fullscreen: remembered.fullscreen,
            remembered,
        };
        // A click beside the terminals, such as on a tab or a header, focuses the whole window.
        cx.on_focus(&this.focus, window, |this, window, cx| {
            if this.keyboard.is_some() {
                this.take_focus(window, cx);
            }
        })
        .detach();
        // Such as a button that goes away once it is pressed: the keyboard goes to what is around
        // it, a sheet or a panel.
        cx.on_focus_lost(window, |this, window, cx| {
            let around = window.focus_lost_restore_target(cx);
            match around.filter(|around| *around != this.focus) {
                Some(around) => around.focus(window, cx),
                None => this.take_focus(window, cx),
            }
        })
        .detach();
        this.take_focus(window, cx);
        this.follow(window, cx);
        this
    }

    /// Every window shows the theme or the setting that this one was trying.
    fn stop_trying(&self, cx: &mut App) {
        if let Some(settings) = self.settings() {
            settings.update(cx, |settings, cx| settings.closed(cx));
        }
        if self.palette.is_some() {
            dinorex_ui::cancel_preview(cx);
        }
    }

    pub fn core(&self) -> &Entity<Core> {
        &self.core
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// Gives the keyboard back to the panes, or to the settings that are over them.
    pub fn take_focus(&self, window: &mut Window, cx: &mut App) {
        if let Some(settings) = self.settings() {
            return settings.focus_handle(cx).focus(window, cx);
        }
        let focus = self.keyboard.as_ref().unwrap_or(&self.focus);
        focus.focus(window, cx);
    }

    /// The keys go to this terminal from now on, unless the user is writing somewhere else. The
    /// find bar of the terminal before belongs to its pane: typing there does not go on.
    pub fn set_keyboard(
        &mut self,
        keyboard: Option<FocusHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.keyboard == keyboard {
            return;
        }
        self.stop_sequence(cx);
        let before = std::mem::replace(&mut self.keyboard, keyboard);
        let pane_before = self.terminals().into_iter().find(|terminal| {
            Some(terminal.focus_handle(cx)) == before && terminal.read(cx).has_focus(window, cx)
        });
        let free = pane_before.is_some()
            || window
                .focused(cx)
                .is_none_or(|focused| focused == self.focus || Some(focused) == before);
        if free {
            self.take_focus(window, cx);
        }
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

    /// The tab on screen in this window.
    pub fn tab<'a>(&self, session: &'a Session) -> Option<&'a Tab> {
        session.window(self.tab.as_ref()?)
    }

    pub fn tab_id(&self) -> Option<&WindowId> {
        self.tab.as_ref()
    }

    /// False once the connection has been lost for a moment.
    pub fn is_connected(&self, cx: &App) -> bool {
        !self.core.read(cx).is_down()
    }

    /// Opens another window that shows the same.
    pub fn new_window(&self, cx: &mut Context<Self>) {
        let id = self.id;
        cx.defer(move |cx| windows::open_beside(id, cx));
    }

    pub fn notices(&self) -> &Entity<NoticeArea> {
        &self.notices
    }

    pub fn notify(&self, notice: Notice, cx: &mut Context<Self>) {
        self.notices.update(cx, |area, cx| area.show(notice, cx));
    }

    /// What the open menu is about, or what a script has named.
    pub fn target(&self) -> Option<&Named> {
        self.target.as_ref()
    }

    pub fn is_picked(&self, id: &WindowId) -> bool {
        self.selection.contains(id)
    }

    /// Follows the server: sessions come and go, and results on screen are no longer news.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.core.read(cx).state().clone();
        self.take_known_ids(cx);
        if self.only_tab && !self.follow_only_tab(cx) {
            return window.remove_window();
        }
        if self.quick.is_some() && !self.follow_quick(cx) {
            return window.remove_window();
        }
        self.follow_sent(cx);
        self.drop_old_undo(cx);
        self.recent.retain(|id| state.session(id).is_some());
        self.selection.retain(|id| {
            state
                .sessions
                .iter()
                .any(|session| session.window(id).is_some())
        });

        let has = |(session, tab): &mut (SessionId, Option<WindowId>)| {
            let session = state.session(session);
            session
                .is_some_and(|session| tab.as_ref().is_none_or(|tab| session.window(tab).is_some()))
        };
        match self.awaited.take_if(has) {
            Some((session, Some(tab))) => self.go_to(&session, &tab, cx),
            Some((session, None)) => self.show_session(&session, cx),
            None => {}
        }
        self.follow_rex_link(window, cx);
        let gone = self
            .session
            .as_ref()
            .is_none_or(|id| state.session(id).is_none());
        let is_ready = self.core.read(cx).is_ready();
        if gone && is_ready && self.quick.is_none() {
            let next = self.recent.pop();
            self.session = next.or_else(|| Some(state.sessions.first()?.id.clone()));
            let core = self.core.read(cx);
            let opens_something = core.folder_to_open.is_some() || core.is_first_run;
            let welcome = self.core.update(cx, |core, _| core.welcome());
            if self.session.is_none() && welcome && !opens_something {
                self.new_session(None, cx);
            }
        }
        if is_ready && !self.only_tab && self.quick.is_none() {
            let folder = self.core.update(cx, |core, _| core.folder_to_open.take());
            if let Some(folder) = folder {
                self.open_folder(folder, cx);
            }
            self.welcome_new_user(cx);
        }

        // For the other windows: what this one shows decides who follows the server.
        self.remember(cx);
        let session = self.session.as_ref().and_then(|id| state.session(id));
        if let Some(session) = session.filter(|_| state.is_connected()) {
            let before = std::mem::replace(&mut self.server, state.server.clone());
            let is_same = |before| {
                state
                    .server
                    .as_ref()
                    .is_some_and(|now| Arc::ptr_eq(now, before))
            };
            let is_back = before.as_ref().is_some_and(|before| !is_same(before));
            self.follow_tab(session, is_back, cx);
            self.core.update(cx, |core, cx| {
                core.balance_new_panes(session, cx);
                core.fill_layouts(session, cx);
            });
        }
        let title = match session.and_then(|session| Some((session, self.tab(session)?))) {
            Some((session, tab)) => {
                let is_active = window.is_window_active();
                let panes = tab.blocks().map(|block| &block.id);
                let seen = panes
                    .filter(|pane| is_active && self.is_watched(&session.id, pane, cx))
                    .cloned()
                    .collect();
                let before = std::mem::replace(&mut self.visited, seen);
                self.core
                    .update(cx, |core, cx| core.show(&self.visited, &before, cx));
                let title = self.core.read(cx).tab(tab).title.plain();
                format!("{title} – {}", session.label)
            }
            None => "dinorex".to_owned(),
        };
        window.set_window_title(&title);
        self.remember(cx);
        self.note_place(window.is_window_active(), cx);
        self.follow_questions(window, cx);
        self.follow_palette(window, cx);
        cx.notify();
    }

    /// Opens the onboarding the very first time, once the types of blocks are known.
    fn welcome_new_user(&mut self, cx: &mut Context<Self>) {
        let core = self.core.read(cx);
        if !core.is_first_run || core.state().catalog.types.is_empty() {
            return;
        }
        self.core.update(cx, |core, _| core.is_first_run = false);
        cx.defer(windows::save);
        match welcome::is_known(self, cx) {
            true => welcome::show(self, cx),
            false if self.session.is_none() => self.new_session(None, cx),
            false => {}
        }
    }

    /// Uses the ids of the server for what was created here, once it has answered.
    fn take_known_ids(&mut self, cx: &App) {
        let core = self.core.read(cx);
        let rex = core.rex();
        let tab = self.tab.take().map(|tab| core.renewed(tab));
        self.tab = tab.map(|tab| known_tab(rex, tab));
        self.selection.rename(|tab| known_tab(rex, tab));
        self.target = self.target.take().map(|named| named.known(rex));
        self.places.know(rex);
        if let Some((asked, _)) = &mut self.asked {
            *asked = asked.clone().known(rex);
        }
    }

    /// `is_back`: the connection was lost, and is there again.
    fn follow_tab(&mut self, session: &Session, is_back: bool, cx: &mut Context<Self>) {
        if self.only_tab {
            return;
        }
        // A tab made here can have its new id in the state before the answer that tells it.
        let waits = |tab: &WindowId| self.core.read(cx).rex().made_window(tab) == Made::Waiting;
        let is_gone = self.tab(session).is_none() && !self.tab.as_ref().is_some_and(waits);
        let leads = windows::leads(self.id, self.host(cx), &session.id, cx);
        if self.tab == session.active_window || !(is_gone || leads) {
            return;
        }
        match &self.tab {
            // The server did not hear of the tabs chosen meanwhile. The keyboard stays here.
            Some(tab) if is_back && !is_gone => self.focus_tab(&session.id, &tab.clone(), cx),
            _ => self.show_tab(session.active_window.clone(), cx),
        }
    }

    /// Changes the tab on screen, here only.
    fn show_tab(&mut self, tab: Option<WindowId>, cx: &mut Context<Self>) {
        if self.tab == tab || self.only_tab {
            return;
        }
        let before = std::mem::replace(&mut self.tab, tab);
        self.remember(cx);
        self.core.update(cx, |core, cx| {
            let before = before.filter(|before| !windows::shows(core.host(), before, cx));
            let mut sessions = core.state().sessions.iter();
            let left = before.and_then(|id| sessions.find_map(|session| session.window(&id)));
            let blocks = left.into_iter().flat_map(Tab::blocks);
            let blocks = blocks.map(|block| block.id.clone()).collect();
            core.saw(blocks, cx);
        });
    }

    /// The user is in this window again: its tab becomes the active one of the session.
    fn come_back(&mut self, cx: &mut Context<Self>) {
        windows::used(self.id, cx);
        let (Some(session), Some(tab)) = (self.session(cx), self.tab.clone()) else {
            return;
        };
        if session.window(&tab).is_some() && session.active_window.as_ref() != Some(&tab) {
            self.focus_tab(&session.id, &tab, cx);
        }
    }

    /// Shows a pane and gives it the focus, whatever tab it is in.
    pub fn go_to_pane(&mut self, session: &SessionId, pane: &BlockId, cx: &mut Context<Self>) {
        if self.is_only_elsewhere(session) {
            let (session, pane) = (session.clone(), pane.clone());
            return in_a_window(cx, move |other, cx| other.go_to_pane(&session, &pane, cx));
        }
        let found = self.find(session, cx);
        let tab = found.as_ref().and_then(|session| session.window_of(pane));
        if let Some(tab) = tab {
            self.go_to(session, &tab.id, cx);
            self.focus_pane(pane, cx);
        }
    }

    fn focus_tab(&mut self, session: &SessionId, tab: &WindowId, cx: &mut Context<Self>) {
        self.core.update(cx, |core, cx| {
            // Without connection, the tab only changes here.
            let _ = core.try_act(cx, |rex| rex.focus_window(session, tab));
        });
    }

    /// Shows a session, on a tab that waits for the user if there is one.
    pub fn show_session(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        if self.is_only_elsewhere(id) {
            let id = id.clone();
            return in_a_window(cx, move |other, cx| other.show_session(&id, cx));
        }
        if self.session.as_ref() == Some(id) || self.only_tab {
            return;
        }
        self.enter_session(id, cx);
        let found = self.session(cx);
        let blocked = found.and_then(|found| self.core.read(cx).blocked_tab(&found));
        if let Some(tab) = blocked {
            self.go_to(id, &tab, cx);
        }
    }

    fn enter_session(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        if self.session.as_ref() == Some(id) || self.only_tab {
            return;
        }
        if let Some(before) = self.session.replace(id.clone()) {
            self.recent.push(before);
        }
        self.recent.retain(|other| other != id);
        self.selection.clear();
        let active = self
            .session(cx)
            .and_then(|found| found.active_window.clone());
        self.show_tab(active, cx);
        self.core.update(cx, |_, cx| cx.notify());
    }

    /// Shows a tab, whatever session it is in.
    pub fn go_to(&mut self, session: &SessionId, tab: &WindowId, cx: &mut Context<Self>) {
        if self.is_only_elsewhere(session) {
            let (session, tab) = (session.clone(), tab.clone());
            return in_a_window(cx, move |other, cx| other.go_to(&session, &tab, cx));
        }
        if self.only_tab {
            return;
        }
        self.hover_card = HoverCard::default();
        self.selection.clear();
        self.enter_session(session, cx);
        self.show_tab(Some(tab.clone()), cx);
        let is_active = |found: Arc<Session>| found.active_window.as_ref() == Some(tab);
        if self.find(session, cx).is_some_and(is_active) {
            return cx.notify();
        }
        self.focus_tab(session, tab, cx);
    }

    /// Creates a session and shows it.
    pub fn new_session(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        let core = self.core.read(cx);
        let shell = core.shell(cx);
        let folder = Settings::get(cx).new_session_folder.trim();
        let shell = match folder {
            "" => shell,
            // It is a folder of this computer.
            _ if !core.is_same_computer() => shell,
            folder => shell.in_folder(&in_home(folder)),
        };
        self.create_session(name, &shell, cx);
    }

    /// Opens a tab in this folder, in the session on screen or in a new one.
    pub fn open_folder(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let shell = self
            .core
            .read(cx)
            .shell(cx)
            .in_folder(&folder.to_string_lossy());
        self.open_in_tab(shell, cx);
    }

    pub fn create_session(
        &mut self,
        name: Option<String>,
        block: &BlockSpec,
        cx: &mut Context<Self>,
    ) {
        let rex = self.core.read(cx).rex().clone();
        let created = rex.create_session(name.as_deref(), block);
        cx.spawn(async move |this, cx| match created.await {
            // It fails only when the window has closed.
            Ok(id) => drop(this.update(cx, |this, cx| this.await_place(id, None, cx))),
            Err(error) => cx.update(|cx| failure::tell(&error, cx)),
        })
        .detach();
    }

    /// Shows a session, and this tab of it, as soon as the state has them.
    fn await_place(&mut self, session: SessionId, tab: Option<WindowId>, cx: &mut Context<Self>) {
        self.awaited = Some((session, tab));
        // Notified by the core, the workspace looks at the state again.
        self.core.update(cx, |_, cx| cx.notify());
    }

    pub fn new_tab(&mut self, session: &SessionId, cx: &mut Context<Self>) {
        self.selection.clear();
        self.enter_session(session, cx);
        let found = self.session(cx);
        let tab = found.as_ref().and_then(|session| self.tab(session));
        let beside = tab.and_then(|tab| tab.focused_block.clone());
        self.core
            .update(cx, |core, cx| core.new_tab(session, beside.as_ref(), cx));
    }

    /// The first click on a tab. Only on the tab on screen does a second one change the name: the
    /// two clicks can also be to go there quickly.
    pub fn note_click(&mut self, tab: &WindowId) {
        self.clicked_shown = self.tab.as_ref() == Some(tab);
    }

    pub fn double_click_tab(
        &mut self,
        session: SessionId,
        tab: WindowId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.clicked_shown {
            self.start_rename(Named::Tab(session, tab), window, cx);
        }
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
        let active = self.tab.as_ref();
        if modifiers.shift {
            let tabs: Vec<_> = found.windows.iter().map(|tab| tab.id.clone()).collect();
            self.selection.extend(tab, active, &tabs);
        } else {
            self.selection.toggle(tab, active);
        }
        cx.notify();
    }

    /// Notes what the next run needs, when it has changed.
    pub fn remember(&mut self, cx: &mut Context<Self>) {
        let memory = WindowMemory {
            host: windows::remembered(self.host(cx)),
            session: self.session.as_ref().map(ToString::to_string),
            tab: self.tab.as_ref().map(ToString::to_string),
            collapsed_sessions: self.collapsed.clone(),
            sidebar_folded: self.folded,
            host_filter: self.host_filter.clone(),
            fullscreen: self.fullscreen,
            only_tab: self.only_tab,
            quick: self.quick.is_some(),
        };
        if memory != self.remembered {
            self.remembered = memory.clone();
            windows::set(self.id, memory, cx);
        }
    }
}
/// The server wants whole paths.
fn in_home(folder: &str) -> String {
    match (folder.strip_prefix('~'), std::env::home_dir()) {
        (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with('/') => {
            format!("{}{rest}", home.display())
        }
        _ => folder.to_owned(),
    }
}
