//! dinorex, a Linux client for the Rex terminal server.

mod actions;
mod activity;
mod bar;
mod blocks;
mod calm;
mod close_card;
mod core;
mod drag;
mod failure;
mod files;
mod gpu;
mod hints;
mod hosts;
mod hover_card;
mod instance;
mod keymap;
#[cfg(test)]
mod live;
mod look;
mod menu;
mod notify;
mod options;
mod palette;
mod panes;
mod prompts;
mod remote;
mod reorder;
mod reveal;
mod server_view;
mod settings;
mod shell;
mod sidebar;
mod sound;
mod tab_parts;
mod tunnels;
mod untrusted;
mod welcome;
mod window_frame;
mod window_mover;
mod windows;
mod workspace;

use crate::core::Core;
use dinorex_ui::{Assets, Settings, force_settings};
use gpui::{App, AsyncApp};
use instance::{Instance, Launches};
use options::Options;
use shell::Shell;
use std::path::PathBuf;
use windows::Memory;

fn main() {
    // `ssh` runs this program to ask the user something.
    if let Some(code) = rex_client::answer_ssh() {
        std::process::exit(code.into());
    }
    let options = match Options::parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("dinorex: {message}\n{}", options::USAGE);
            std::process::exit(2);
        }
    };
    gpu::skip_absent_drivers();
    match instance::claim(options.folder.as_deref()) {
        Instance::AlreadyRunning => println!("dinorex is already running."),
        Instance::First(launches) => start(options, launches),
    }
}

fn start(options: Options, launches: Launches) {
    let app = gpui_platform::application().with_assets(Assets);
    app.run(move |cx| {
        let is_first_run = windows::is_first_run();
        let remembered = Memory::load();
        let defaults = Settings::default();
        let settings = Settings {
            sidebar_width: remembered
                .sidebar_width
                .map_or(defaults.sidebar_width, gpui::px),
            ..defaults
        };
        dinorex_ui::init(settings, cx);
        dinorex_ui::follow_user_files(cx);
        remembered.keep_tabs_place(cx);
        force_settings(cx, |settings| {
            settings.color_scheme = options.color_scheme.unwrap_or(settings.color_scheme);
            settings.toolbar_placement = options.tabs.unwrap_or(settings.toolbar_placement);
        });
        dinorex_term_view::init(cx);
        let server = rex_client::Options {
            same_computer: !options.remote,
            ..rex_client::Options::default()
        };
        let start = Start {
            folder: options.folder,
            is_first_run,
        };
        cx.spawn(async move |cx| {
            // All in one update: a notice about a wrong file waits for the first window.
            cx.update(|cx| open(remembered, server, start, cx));
            follow_launches(launches, cx).await
        })
        .detach();
    });
}

struct Start {
    /// Where to open a tab.
    folder: Option<PathBuf>,
    is_first_run: bool,
}

fn open(memory: Memory, server: rex_client::Options, start: Start, cx: &mut App) {
    drag::init(cx);
    files::init(files::Places::of_the_user(), cx);
    tunnels::init(cx);
    sound::init(cx);
    match Core::start(server, memory.marks.clone(), cx) {
        Ok(core) => {
            core.update(cx, |core, _| {
                core.folder_to_open = start.folder;
                core.is_first_run = start.is_first_run;
            });
            let saved = hosts::File::of_the_user();
            hosts::start(core.clone(), saved, memory.hosts.clone(), cx);
            notify::start(&core, cx);
            keymap::start(&core, keymap::own_path(), cx);
            remote::start(&core, cx);
            prompts::start(&core, cx);
            palette::recent_paths::init(memory.recent_paths.clone(), cx);
            windows::restore(core, memory, cx);
            settings::follow_mistakes(cx)
        }
        Err(error) => {
            eprintln!("dinorex: {error}");
            std::process::exit(1);
        }
    }
}

/// Launching dinorex again shows the window used last, with a new tab when a folder is given.
async fn follow_launches(mut launches: Launches, cx: &mut AsyncApp) {
    while let Some(launch) = launches.next().await {
        cx.update(|cx| {
            let window = windows::last(cx);
            let folder = launch.folder.clone();
            let window = window.and_then(|window| window.downcast::<Shell>());
            let shown = window.map(|window| {
                window.update(cx, |shell, window, cx| {
                    window.activate_window();
                    if let Some(folder) = folder {
                        shell
                            .workspace
                            .update(cx, |workspace, cx| workspace.open_folder(folder, cx));
                    }
                })
            });
            // Without a window the app is stopping: the other one takes its place.
            if let Some(Ok(())) = shown {
                launch.answer();
            }
        });
    }
}
