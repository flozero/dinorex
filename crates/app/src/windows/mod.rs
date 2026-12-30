//! The open windows, and what is saved about them. The desktop decides where they are.

mod list;
mod memory;

pub use memory::{Memory, WindowMemory, state_folder};

use crate::core::Core;
use crate::drag::drag;
use crate::hosts::{self, HostId};
use crate::palette::recent_paths;
use crate::quick_terminal;
use crate::shell::Shell;
use crate::workspace::Workspace;
use dinorex_ui::{Notice, Settings};
use gpui::{
    AnyWindowHandle, App, BorrowAppContext, Context, Entity, Global, QuitMode, Window,
    WindowHandle, WindowId,
};
use list::WindowList;
use memory::Saver;
use std::time::Instant;

struct Windows {
    core: Entity<Core>,
    list: WindowList<WindowId>,
    saver: Saver,
    saved: Memory,
    /// The app goes on when its last window closes.
    stays: bool,
    /// What the user has to know, until there is a window to say it.
    notices: Vec<Notice>,
}

impl Global for Windows {}

/// Keeps the windows of the last run until [`show`].
pub fn init(core: Entity<Core>, memory: Memory, cx: &mut App) {
    let mut list = WindowList::default();
    list.wait(memory.windows.clone());
    cx.set_global(Windows {
        core,
        list,
        saver: Saver::new(),
        saved: memory.clone(),
        stays: false,
        notices: Vec::new(),
    });
    cx.on_window_closed(|cx, id| {
        cx.update_global(|windows: &mut Windows, _| windows.list.close(id, Instant::now()));
        drag(cx).update(cx, |drag, cx| drag.window_closed(id, cx));
        save(cx);
        tell_all(cx);
    })
    .detach();
    cx.on_app_quit(|cx| {
        cx.update_global(|windows: &mut Windows, _| windows.saver.finish());
        async {}
    })
    .detach();
}

/// Brings the window used last in front, or opens the ones that wait.
pub fn show(cx: &mut App) {
    if let Some(id) = cx.global::<Windows>().list.last_normal() {
        return activate(id, cx);
    }
    if !open_waiting(cx) {
        open_one(cx);
    }
}

/// False when none waits.
fn open_waiting(cx: &mut App) -> bool {
    let waiting = cx.update_global(|windows: &mut Windows, _| windows.list.take_waiting());
    let any = !waiting.is_empty();
    for window in waiting {
        open(window, cx);
    }
    any
}

/// The panel of the Quick Terminal comes and goes: from its first use, the app goes on without
/// windows, with its copies, its tunnels and its notifications, until the user quits.
pub fn stay_running(cx: &mut App) {
    cx.update_global(|windows: &mut Windows, _| windows.stays = true);
    follow_quit_mode(cx);
}

fn follow_quit_mode(cx: &mut App) {
    let windows = cx.global::<Windows>();
    let mode = match windows.stays || windows.list.has_waiting() {
        true => QuitMode::Explicit,
        false => QuitMode::Default,
    };
    cx.set_quit_mode(mode);
}

/// Hides the app when it is in front, else shows it. Wayland cannot hide a window: they close, and
/// the app goes on without them. The server has all that they show.
pub fn toggle_visibility(cx: &mut App) {
    let list = &cx.global::<Windows>().list;
    let front = cx.active_window().map(|window| window.window_id());
    if !list.normal().any(|(id, _)| Some(*id) == front) {
        return show(cx);
    }
    let open: Vec<_> = list.normal().cloned().collect();
    let (ids, memories) = open.into_iter().unzip::<_, _, Vec<_>, _>();
    cx.update_global(|windows: &mut Windows, _| windows.list.wait(memories));
    follow_quit_mode(cx);
    for id in ids {
        close(id, cx);
    }
}

/// The panel of the Quick Terminal, when it is open.
pub fn quick(cx: &App) -> Option<WindowId> {
    cx.global::<Windows>().list.quick()
}

pub fn core(cx: &App) -> Entity<Core> {
    cx.global::<Windows>().core.clone()
}

/// The hidden windows come back with a new one: the app is not hidden any more.
fn open(memory: WindowMemory, cx: &mut App) {
    open_waiting(cx);
    quick_terminal::give_way(cx);
    let host = memory.host.clone().map(HostId::from);
    let host = host.and_then(|host| hosts::core_to_show(&host, cx));
    let memory = match (&host, &memory.host) {
        // The user has removed it: its ids mean nothing here.
        (None, Some(_)) => WindowMemory {
            host: None,
            session: None,
            tab: None,
            ..memory
        },
        _ => memory,
    };
    let core = host.unwrap_or_else(|| cx.global::<Windows>().core.clone());
    crate::shell::open(core, memory, cx);
    follow_quit_mode(cx);
}

/// Opens a window that shows the same as this one. The panel of the Quick Terminal keeps its
/// session for itself.
pub fn open_beside(id: WindowId, cx: &mut App) {
    let list = &cx.global::<Windows>().list;
    let memory = list.memory(id).filter(|memory| !memory.quick);
    let memory = memory.cloned().unwrap_or_default();
    open(
        WindowMemory {
            fullscreen: false,
            only_tab: false,
            ..memory
        },
        cx,
    );
}

/// How the memory of a window names a host.
pub fn remembered(host: &HostId) -> Option<String> {
    (*host != hosts::HERE).then(|| host.to_string())
}

/// Opens a window that shows what it finds.
pub fn open_one(cx: &mut App) {
    open(fresh(cx), cx);
}

/// A new window lists the same hosts as the last one.
fn fresh(cx: &App) -> WindowMemory {
    let list = &cx.global::<Windows>().list;
    let last = list.last_normal().and_then(|id| list.memory(id));
    WindowMemory {
        host_filter: last
            .map(|last| last.host_filter.clone())
            .unwrap_or_default(),
        ..WindowMemory::default()
    }
}

/// Opens a window that shows this session.
pub fn open_session(host: &HostId, session: &rex_client::SessionId, cx: &mut App) {
    let memory = WindowMemory {
        host: remembered(host),
        session: Some(session.to_string()),
        ..fresh(cx)
    };
    open(memory, cx);
}

/// Opens a window for this tab only.
pub fn open_for(
    host: &HostId,
    session: &rex_client::SessionId,
    tab: &rex_client::WindowId,
    cx: &mut App,
) {
    let memory = WindowMemory {
        host: remembered(host),
        session: Some(session.to_string()),
        tab: Some(tab.to_string()),
        only_tab: true,
        ..WindowMemory::default()
    };
    open(memory, cx);
}

/// The window made for this tab.
pub fn holder(host: &HostId, tab: &rex_client::WindowId, cx: &App) -> Option<WindowId> {
    cx.global::<Windows>().list.holder(host, tab.as_str())
}

pub fn count(cx: &App) -> usize {
    cx.global::<Windows>().list.count()
}

pub fn activate(id: WindowId, cx: &mut App) {
    make_way(id, cx);
    later(id, cx, |window| window.activate_window());
}

/// The user goes to this window: the panel of the Quick Terminal leaves, or stays if it is this
/// one.
pub fn make_way(id: WindowId, cx: &mut App) {
    match quick(cx) == Some(id) {
        true => quick_terminal::show(cx),
        false => quick_terminal::give_way(cx),
    }
}

pub fn close(id: WindowId, cx: &mut App) {
    later(id, cx, |window| window.remove_window());
}

/// That window may be in the middle of an update.
fn later(id: WindowId, cx: &mut App, run: fn(&mut Window)) {
    cx.defer(move |cx| {
        let mut windows = cx.windows().into_iter();
        if let Some(window) = windows.find(|window| window.window_id() == id) {
            // It fails only when the window has just closed.
            let _ = window.update(cx, |_, window, _| run(window));
        }
    });
}

/// The tabs that have a window of their own are not the same any more: the others show it.
fn tell_all(cx: &mut App) {
    cx.defer(|cx| {
        let cores: Vec<_> = hosts::cores(cx).cloned().collect();
        for core in cores {
            core.update(cx, |_, cx| cx.notify());
        }
    });
}

/// The window used last. It can be the panel of the Quick Terminal.
pub fn last(cx: &App) -> Option<AnyWindowHandle> {
    let id = cx.global::<Windows>().list.last()?;
    handle(id, cx)
}

/// The same, but never the panel of the Quick Terminal.
pub fn last_normal(cx: &App) -> Option<AnyWindowHandle> {
    let id = cx.global::<Windows>().list.last_normal()?;
    handle(id, cx)
}

/// See [`WindowList::last_with_tabs`].
pub fn last_with_tabs(cx: &App) -> Option<WindowHandle<Shell>> {
    let id = cx.global::<Windows>().list.last_with_tabs()?;
    handle(id, cx)?.downcast::<Shell>()
}

/// The same. Opens one if there is none.
pub fn with_tabs(cx: &mut App) -> Option<WindowHandle<Shell>> {
    // The app may be hidden.
    if count(cx) == 0 {
        show(cx);
    }
    if last_with_tabs(cx).is_none() {
        open_one(cx);
    }
    last_with_tabs(cx)
}

/// Does this in a window that shows the host, and brings it in front. The user asked for it.
pub fn on_host(
    host: HostId,
    cx: &mut App,
    run: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
) {
    if let Some(shell) = with_tabs(cx) {
        activate(shell.window_id(), cx);
    }
    behind_on_host(host, cx, run);
}

/// The same, and the window stays where it is on the screen.
pub fn behind_on_host(
    host: HostId,
    cx: &mut App,
    run: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
) {
    // That window may be in the middle of an update.
    cx.defer(move |cx| {
        let Some(shell) = with_tabs(cx) else { return };
        // It fails only when the window has just closed.
        let _ = shell.update(cx, |shell, window, cx| {
            shell.workspace.update(cx, |workspace, cx| {
                if workspace.enter_host(&host, window, cx) {
                    run(workspace, window, cx);
                }
            })
        });
    });
}

/// See [`WindowList::last_on`].
pub fn last_on(host: &HostId, cx: &App) -> Option<WindowHandle<Shell>> {
    let id = cx.global::<Windows>().list.last_on(host)?;
    handle(id, cx)?.downcast::<Shell>()
}

/// See [`WindowList::home`].
pub fn home(
    host: &HostId,
    session: &rex_client::SessionId,
    tab: Option<&rex_client::WindowId>,
    cx: &App,
) -> Option<WindowHandle<Shell>> {
    let list = &cx.global::<Windows>().list;
    let id = list.home(
        host,
        session.as_str(),
        tab.map(rex_client::WindowId::as_str),
    )?;
    handle(id, cx)?.downcast::<Shell>()
}

fn handle(id: WindowId, cx: &App) -> Option<AnyWindowHandle> {
    let mut windows = cx.windows().into_iter();
    windows.find(|window| window.window_id() == id)
}

/// The user has gone to this window.
pub fn used(id: WindowId, cx: &mut App) {
    cx.update_global(|windows: &mut Windows, _| windows.list.used(id));
    save(cx);
    crate::notify::tidy(cx);
}

/// The user leaves this window, which closes soon.
pub fn left(id: WindowId, cx: &mut App) {
    cx.update_global(|windows: &mut Windows, _| windows.list.left(id));
}

/// Keeps a notice for the next window.
pub fn keep_notice(notice: Notice, cx: &mut App) {
    cx.update_global(|windows: &mut Windows, _| {
        if let Some(topic) = &notice.topic {
            windows.drop_notices(topic);
        }
        windows.notices.push(notice);
    });
}

pub fn keeps_notice(topic: &str, cx: &App) -> bool {
    let mut notices = cx.global::<Windows>().notices.iter();
    notices.any(|notice| notice.topic.as_deref() == Some(topic))
}

pub fn take_notices(cx: &mut App) -> Vec<Notice> {
    cx.update_global(|windows: &mut Windows, _| std::mem::take(&mut windows.notices))
}

pub fn dismiss_kept(topic: &str, cx: &mut App) {
    cx.update_global(|windows: &mut Windows, _| windows.drop_notices(topic));
}

impl Windows {
    fn drop_notices(&mut self, topic: &str) {
        let is_about = |notice: &Notice| notice.topic.as_deref() == Some(topic);
        self.notices.retain(|notice| !is_about(notice));
    }
}

/// What the user works in, if a window of the app is in front.
pub fn front(cx: &App) -> Option<Entity<Workspace>> {
    let shell = cx.active_window()?.downcast::<Shell>()?;
    // It fails only when the window has just closed.
    Some(shell.read(cx).ok()?.workspace.clone())
}

/// Notes what a window shows, for the other windows and for the next run.
pub fn set(id: WindowId, memory: WindowMemory, cx: &mut App) {
    let is_new_holder = memory.only_tab && {
        let before = cx.global::<Windows>().list.memory(id);
        before.is_none_or(|before| before.tab != memory.tab)
    };
    cx.update_global(|windows: &mut Windows, _| windows.list.set(id, memory));
    save(cx);
    crate::notify::tidy(cx);
    if is_new_holder {
        tell_all(cx);
    }
}

/// See [`WindowList::leads`].
pub fn leads(id: WindowId, host: &HostId, session: &rex_client::SessionId, cx: &App) -> bool {
    cx.global::<Windows>()
        .list
        .leads(id, host, session.as_str())
}

/// Whether a window, or the Quick Terminal, shows this host.
pub fn use_host(host: &HostId, cx: &App) -> bool {
    let windows = cx.try_global::<Windows>();
    windows.is_some_and(|windows| windows.list.shows_host(host))
}

/// Whether a window shows this tab.
pub fn shows(host: &HostId, tab: &rex_client::WindowId, cx: &App) -> bool {
    cx.global::<Windows>().list.shows(host, tab.as_str())
}

pub fn shows_session(host: &HostId, session: &rex_client::SessionId, cx: &App) -> bool {
    cx.global::<Windows>()
        .list
        .shows_session(host, session.as_str())
}

/// Saves what the next run needs, when it has changed.
pub fn save(cx: &mut App) {
    // The first news of the server can come before the windows.
    let Some(windows) = cx.try_global::<Windows>() else {
        return;
    };
    let core = windows.core.read(cx);
    let (marks, welcomed) = (core.marks().clone(), !core.is_first_run);
    let given_origins = core.given_origins.clone();
    let hosts = hosts::shared(cx).read(cx).marks(cx);
    let settings = Settings::get(cx);
    let sidebar_width = settings.sidebar_width.into();
    let recent_paths = recent_paths::get(cx).to_vec();
    cx.update_global(|windows: &mut Windows, _| {
        let mut restored = windows.list.to_restore();
        for window in &mut restored {
            // An id made here means nothing in the next run.
            window
                .tab
                .take_if(|tab| rex_client::WindowId::new(tab).is_pending());
        }
        let memory = Memory {
            windows: restored,
            tabs: None,
            sidebar_width: Some(sidebar_width),
            recent_paths,
            marks,
            hosts,
            given_origins,
            welcomed,
        };
        if memory != windows.saved {
            windows.saved = memory.clone();
            windows.saver.save(memory);
        }
    });
}
