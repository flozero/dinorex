//! dinorex, a Linux client for the Rex terminal server.

mod actions;
mod bar;
mod close_card;
mod core;
mod demo;
mod drag;
mod failure;
mod grid;
mod instance;
#[cfg(test)]
mod live;
mod menu;
mod options;
mod panes;
mod rename_field;
mod reorder;
mod server_view;
mod session_popup;
mod shell;
mod sidebar;
mod tab_parts;
mod window_frame;
mod window_mover;
mod windows;
mod workspace;

use crate::core::Core;
use dinorex_ui::{Assets, Settings};
use gpui::{App, AsyncApp};
use instance::{Instance, Launches};
use options::Options;
use windows::Memory;

fn main() {
    let options = match Options::parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("dinorex: {message}\n{}", options::USAGE);
            std::process::exit(2);
        }
    };
    if options.demo {
        start(options, |_, cx| demo::open(cx));
        return;
    }
    match instance::claim() {
        Instance::AlreadyRunning => println!("dinorex is already running."),
        Instance::First(launches) => start(options, move |memory, cx| {
            open(memory, cx);
            cx.spawn(async move |cx| follow_launches(launches, cx).await)
                .detach();
        }),
    }
}

fn start(options: Options, open: impl FnOnce(Memory, &mut App) + 'static) {
    let app = gpui_platform::application().with_assets(Assets);
    app.run(move |cx| {
        let remembered = Memory::load();
        let defaults = Settings::default();
        let place = remembered.tabs.as_deref().and_then(options::placement);
        let settings = Settings {
            color_scheme: options.color_scheme,
            toolbar_placement: options.tabs.or(place).unwrap_or_default(),
            sidebar_width: remembered
                .sidebar_width
                .map_or(defaults.sidebar_width, gpui::px),
            ..defaults
        };
        dinorex_ui::init(settings, cx);
        dinorex_term_view::init(cx);
        open(remembered, cx);
    });
}

fn open(memory: Memory, cx: &mut App) {
    actions::bind_keys(cx);
    drag::init(cx);
    match Core::start(rex_client::Options::default(), cx) {
        Ok(core) => windows::restore(core, memory, cx),
        Err(error) => {
            eprintln!("dinorex: {error}");
            std::process::exit(1);
        }
    }
}

/// Launching dinorex again shows the window used last.
async fn follow_launches(mut launches: Launches, cx: &mut AsyncApp) {
    while let Some(launch) = launches.next().await {
        cx.update(|cx| {
            let window = windows::last(cx);
            let shown =
                window.map(|window| window.update(cx, |_, window, _| window.activate_window()));
            // Without a window the app is stopping: the other one takes its place.
            if let Some(Ok(())) = shown {
                launch.answer();
            }
        });
    }
}
