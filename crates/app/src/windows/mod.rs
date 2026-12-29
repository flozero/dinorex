//! The open windows, and what is saved about them. The desktop decides where they are.

mod list;
mod memory;

pub use memory::{Memory, WindowMemory, is_first_run};

use crate::core::Core;
use crate::drag::drag;
use crate::palette::recent_paths;
use crate::quick_terminal;
use dinorex_ui::{Notice, Settings};
use gpui::{AnyWindowHandle, App, BorrowAppContext, Entity, Global, QuitMode, Window, WindowId};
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
        open(WindowMemory::default(), cx);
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
    let core = cx.global::<Windows>().core.clone();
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

/// Opens a window that shows this session.
pub fn open_session(session: &rex_client::SessionId, cx: &mut App) {
    let memory = WindowMemory {
        session: Some(session.to_string()),
        ..WindowMemory::default()
    };
    open(memory, cx);
}

/// Opens a window for this tab only.
pub fn open_for(session: &rex_client::SessionId, tab: &rex_client::WindowId, cx: &mut App) {
    let memory = WindowMemory {
        session: Some(session.to_string()),
        tab: Some(tab.to_string()),
        only_tab: true,
        ..WindowMemory::default()
    };
    open(memory, cx);
}

/// The window made for this tab.
pub fn holder(tab: &rex_client::WindowId, cx: &App) -> Option<WindowId> {
    cx.global::<Windows>().list.holder(tab.as_str())
}

pub fn count(cx: &App) -> usize {
    cx.global::<Windows>().list.count()
}

pub fn activate(id: WindowId, cx: &mut App) {
    if quick(cx) != Some(id) {
        quick_terminal::give_way(cx);
    }
    later(id, cx, |window| window.activate_window());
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
    let core = cx.global::<Windows>().core.clone();
    cx.defer(move |cx| core.update(cx, |_, cx| cx.notify()));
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

/// The tab that the user looks at, if the window in front shows one. `None`: no window of the app
/// is in front.
pub fn front_tab(cx: &App) -> Option<Option<rex_client::WindowId>> {
    let front = cx.active_window()?;
    let memory = cx.global::<Windows>().list.memory(front.window_id())?;
    Some(memory.tab.as_deref().map(rex_client::WindowId::new))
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
pub fn leads(id: WindowId, session: &rex_client::SessionId, cx: &App) -> bool {
    cx.global::<Windows>().list.leads(id, session.as_str())
}

/// Whether a window shows this tab.
pub fn shows(tab: &rex_client::WindowId, cx: &App) -> bool {
    cx.global::<Windows>().list.shows(tab.as_str())
}

pub fn shows_session(session: &rex_client::SessionId, cx: &App) -> bool {
    cx.global::<Windows>().list.shows_session(session.as_str())
}

/// Saves what the next run needs, when it has changed.
pub fn save(cx: &mut App) {
    // The first news of the server can come before the windows.
    let Some(windows) = cx.try_global::<Windows>() else {
        return;
    };
    let marks = windows.core.read(cx).marks().clone();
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
        };
        if memory != windows.saved {
            windows.saved = memory.clone();
            windows.saver.save(memory);
        }
    });
}
