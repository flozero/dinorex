//! dinorex, a Linux client for the Rex terminal server.

mod actions;
mod activity;
mod agents;
mod autostart;
mod bar;
mod blocks;
mod calm;
mod close_card;
mod command;
mod core;
mod diagnostics;
mod drag;
mod edges;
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
mod quick_terminal;
mod remote;
mod reorder;
mod request;
mod reveal;
mod rex_link;
mod server_view;
mod settings;
mod shell;
mod sidebar;
mod sound;
mod swipe;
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
use request::Request;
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
    match instance::claim(&options.request) {
        Instance::AlreadyRunning if options.request == Request::Quit => {}
        Instance::AlreadyRunning => println!("dinorex is already running."),
        Instance::First(_) if options.request == Request::Quit => {
            println!("dinorex is not running.")
        }
        Instance::First(launches) => start(options, launches),
    }
}

fn start(options: Options, launches: Launches) {
    let app = gpui_platform::application().with_assets(Assets);
    app.run(move |cx| {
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
        dinorex_ui::watch_fonts(cx);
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
        cx.spawn(async move |cx| {
            // All in one update: a notice about a wrong file waits for the first window.
            cx.update(|cx| open(remembered, server, options.request, cx));
            follow_launches(launches, cx).await
        })
        .detach();
    });
}

/// The copies of the files of other programs, from before dinorex had them changed.
fn kept_files() -> Option<std::path::PathBuf> {
    Some(windows::state_folder()?.join("kept"))
}

fn open(memory: Memory, server: rex_client::Options, request: Request, cx: &mut App) {
    let is_remote = !server.same_computer;
    drag::init(cx);
    files::init(files::Places::of_the_user(), cx);
    tunnels::init(cx);
    sound::init(cx);
    match Core::start(server, memory.marks.clone(), cx) {
        Ok(core) => {
            core.update(cx, |core, _| {
                core.is_first_run = !memory.welcomed;
                core.given_origins = memory.given_origins.clone();
            });
            let saved = hosts::File::of_the_user();
            hosts::start(core.clone(), saved, memory.hosts.clone(), cx);
            hosts::network::follow(cx);
            notify::start(cx);
            agents::init(agents::Tool::default(), kept_files(), cx);
            keymap::start(&core, keymap::own_path(), cx);
            remote::start(&core, cx);
            prompts::start(&core, cx);
            palette::recent_paths::init(memory.recent_paths.clone(), cx);
            windows::init(core, memory, cx);
            request.answer(cx);
            autostart::follow(is_remote, cx);
            settings::follow_mistakes(cx)
        }
        Err(error) => {
            eprintln!("dinorex: {error}");
            std::process::exit(1);
        }
    }
}

/// Does what the later launches ask.
async fn follow_launches(mut launches: Launches, cx: &mut AsyncApp) {
    while let Some(launch) = launches.next().await {
        cx.update(|cx| {
            let message = launch.message.clone();
            if let Some(token) = message.token {
                gpui_linux::set_activation_token(token);
            }
            message.request.answer(cx);
            launch.answer();
        });
    }
}
