//! dinorex, a Linux client for the Rex terminal server.

mod demo;
mod empty_state;
mod grid;
mod instance;
mod options;
mod shell;
mod toolbar;
mod window_frame;

use dinorex_ui::{Assets, Settings};
use gpui::{App, AsyncApp};
use instance::{Instance, Launches};
use options::Options;

fn main() {
    let options = match Options::parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("dinorex: {message}\n{}", options::USAGE);
            std::process::exit(2);
        }
    };
    if options.demo {
        start(options, demo::open);
        return;
    }
    match instance::claim() {
        Instance::AlreadyRunning => println!("dinorex is already running."),
        Instance::First(launches) => start(options, move |cx| {
            shell::open(cx);
            cx.spawn(async move |cx| follow_launches(launches, cx).await)
                .detach();
        }),
    }
}

fn start(options: Options, open: impl FnOnce(&mut App) + 'static) {
    let app = gpui_platform::application().with_assets(Assets);
    app.run(move |cx| {
        let settings = Settings {
            color_scheme: options.color_scheme,
            ..Default::default()
        };
        dinorex_ui::init(settings, cx);
        open(cx);
    });
}

/// Launching dinorex again shows the window that is already open.
async fn follow_launches(mut launches: Launches, cx: &mut AsyncApp) {
    while launches.next().await {
        cx.update(|cx| {
            if let Some(window) = cx.windows().first() {
                // It fails only when the window has just closed.
                let _ = window.update(cx, |_, window, _| window.activate_window());
            }
        });
    }
}
