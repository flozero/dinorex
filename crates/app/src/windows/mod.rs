//! The open windows, and what is saved about them. The desktop decides where they are.

mod list;
mod memory;

pub use memory::{Memory, WindowMemory};

use crate::core::Core;
use crate::drag::drag;
use crate::options::placement_name;
use dinorex_ui::Settings;
use gpui::{AnyWindowHandle, App, BorrowAppContext, Entity, Global, WindowId};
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
    let core = cx.global::<Windows>().core.clone();
    crate::shell::open(core, memory, cx);
}

/// Opens a window that shows the same as this one.
pub fn open_beside(id: WindowId, cx: &mut App) {
    let list = &cx.global::<Windows>().list;
    let memory = list.memory(id).cloned().unwrap_or_default();
    open(
        WindowMemory {
            fullscreen: false,
            ..memory
        },
        cx,
    );
}

/// Opens a window like this one on a tab.
pub fn open_on(
    id: WindowId,
    session: &rex_client::SessionId,
    tab: &rex_client::WindowId,
    cx: &mut App,
) {
    let list = &cx.global::<Windows>().list;
    let memory = list.memory(id).cloned().unwrap_or_default();
    open(
        WindowMemory {
            session: Some(session.to_string()),
            tab: Some(tab.to_string()),
            fullscreen: false,
            ..memory
        },
        cx,
    );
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
}

/// Notes what a window shows, for the other windows and for the next run.
pub fn set(id: WindowId, memory: WindowMemory, cx: &mut App) {
    cx.update_global(|windows: &mut Windows, _| windows.list.set(id, memory));
    save(cx);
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
    let settings = Settings::get(cx);
    let tabs = placement_name(settings.toolbar_placement).to_owned();
    let sidebar_width = settings.sidebar_width.into();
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
            tabs: Some(tabs),
            sidebar_width: Some(sidebar_width),
        };
        if memory != windows.saved {
            windows.saved = memory.clone();
            windows.saver.save(memory);
        }
    });
}
