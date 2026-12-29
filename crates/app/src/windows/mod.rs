//! The open windows, and what is saved about them. The desktop decides where they are.

mod list;
mod memory;

pub use memory::{Memory, WindowMemory, is_first_run};

use crate::core::Core;
use crate::drag::drag;
use crate::hosts::{self, HostId};
use crate::palette::recent_paths;
use dinorex_ui::Settings;
use gpui::{AnyWindowHandle, App, BorrowAppContext, Entity, Global, Window, WindowId};
use list::WindowList;
use memory::Saver;
use std::time::Instant;

struct Windows {
    core: Entity<Core>,
    list: WindowList<WindowId>,
    saver: Saver,
    saved: Memory,
}

impl Global for Windows {}

/// Opens the windows of the last run, or a first one.
pub fn restore(core: Entity<Core>, memory: Memory, cx: &mut App) {
    cx.set_global(Windows {
        core,
        list: WindowList::default(),
        saver: Saver::new(),
        saved: memory.clone(),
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
    if memory.windows.is_empty() {
        return open(WindowMemory::default(), cx);
    }
    for window in memory.windows {
        open(window, cx);
    }
}

fn open(memory: WindowMemory, cx: &mut App) {
    let host = memory.host.clone().map(HostId::from);
    let host = host.and_then(|host| hosts::get(&host, cx)?.core.clone());
    let memory = match (&host, &memory.host) {
        // It is not connected any more: its ids mean nothing here.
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
}

/// Opens a window that shows the same as this one.
pub fn open_beside(id: WindowId, cx: &mut App) {
    let list = &cx.global::<Windows>().list;
    let memory = list.memory(id).cloned().unwrap_or_default();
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

/// Opens a window that shows this session.
pub fn open_session(host: &HostId, session: &rex_client::SessionId, cx: &mut App) {
    let memory = WindowMemory {
        host: remembered(host),
        session: Some(session.to_string()),
        ..WindowMemory::default()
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
    cx.defer(|cx| {
        let cores: Vec<_> = hosts::cores(cx).cloned().collect();
        for core in cores {
            core.update(cx, |_, cx| cx.notify());
        }
    });
}

/// The window used last.
pub fn last(cx: &App) -> Option<AnyWindowHandle> {
    let id = cx.global::<Windows>().list.last()?;
    let mut windows = cx.windows().into_iter();
    windows.find(|window| window.window_id() == id)
}

/// The user has gone to this window.
pub fn used(id: WindowId, cx: &mut App) {
    cx.update_global(|windows: &mut Windows, _| windows.list.used(id));
    save(cx);
    crate::notify::tidy(cx);
}

/// The tab that the user looks at, if the window in front shows one. `None`: no window of the app
/// is in front.
pub fn front_tab(cx: &App) -> Option<Option<(HostId, rex_client::WindowId)>> {
    let front = cx.active_window()?;
    let memory = cx.global::<Windows>().list.memory(front.window_id())?;
    let host = memory.host.clone().map_or(hosts::HERE, HostId::from);
    let tab = memory.tab.as_deref().map(rex_client::WindowId::new);
    Some(tab.map(|tab| (host, tab)))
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
    let marks = windows.core.read(cx).marks().clone();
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
        };
        if memory != windows.saved {
            windows.saved = memory.clone();
            windows.saver.save(memory);
        }
    });
}
