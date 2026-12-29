//! Opens one terminal of a Rex server in a window.
//!
//! `terminal SOCKET [--light] [--inactive] [--stats] [--files] [--block SESSION BLOCK | -- program args…]`
//!
//! Without a block, it creates a session with the program, or with a shell. `--stats` prints how
//! long drawings take, once a second. `--files` follows the settings and the themes of the user.
//!
//! Ctrl+Shift+F finds, Alt+G and Ctrl+Shift+G go to the next match, Ctrl+Shift+Up and Down to the
//! next prompt, and Ctrl+Shift+M is copy mode.

use std::cell::Cell;
use std::path::PathBuf;
use std::process::exit;
use std::rc::Rc;
use std::time::{Duration, Instant};

use dinorex_term_view::{TerminalEvent, TerminalView};
use dinorex_ui::{Assets, ColorScheme, Settings, Theme};
use gpui::{
    App, AsyncApp, Bounds, Context, Entity, IntoElement, KeyBinding, Render, Window, WindowOptions,
    actions, canvas, div, prelude::*, px, size,
};
use rex_client::{BlockId, BlockSpec, Options, Rex, SessionId, Update, Updates};

actions!(
    example,
    [
        Find,
        FindNext,
        FindPrevious,
        PreviousPrompt,
        NextPrompt,
        CopyMode
    ]
);

#[derive(Default)]
struct Args {
    socket: PathBuf,
    light: bool,
    inactive: bool,
    stats: bool,
    files: bool,
    block: Option<(SessionId, BlockId)>,
    command: Vec<String>,
}

fn parse() -> Option<Args> {
    let mut words = std::env::args().skip(1);
    let mut args = Args {
        socket: words.next()?.into(),
        ..Default::default()
    };
    while let Some(word) = words.next() {
        match word.as_str() {
            "--light" => args.light = true,
            "--inactive" => args.inactive = true,
            "--stats" => args.stats = true,
            "--files" => args.files = true,
            "--block" => {
                let session = SessionId::new(&words.next()?);
                args.block = Some((session, BlockId::new(&words.next()?)));
            }
            "--" => args.command = words.by_ref().collect(),
            _ => return None,
        }
    }
    Some(args)
}

fn main() {
    let Some(args) = parse() else {
        eprintln!(
            "usage: terminal SOCKET [--light] [--inactive] [--stats] [--files] [--block SESSION BLOCK | -- program args…]"
        );
        exit(2);
    };
    let app = gpui_platform::application().with_assets(Assets);
    app.run(move |cx| {
        let settings = Settings {
            color_scheme: if args.light {
                ColorScheme::Light
            } else {
                ColorScheme::Dark
            },
            ..Default::default()
        };
        dinorex_ui::init(settings, cx);
        if args.files {
            dinorex_ui::follow_user_files(cx);
        }
        dinorex_term_view::init(cx);
        dinorex_term_view::bind(cx);
        cx.bind_keys([
            KeyBinding::new("ctrl-shift-f", Find, None),
            KeyBinding::new("alt-g", FindNext, None),
            KeyBinding::new("ctrl-shift-g", FindPrevious, None),
            KeyBinding::new("ctrl-shift-up", PreviousPrompt, None),
            KeyBinding::new("ctrl-shift-down", NextPrompt, None),
            KeyBinding::new("ctrl-shift-m", CopyMode, None),
        ]);
        cx.spawn(async move |cx| {
            if let Err(error) = start(args, cx).await {
                eprintln!("terminal: {error}");
                exit(1);
            }
        })
        .detach();
    });
}

async fn start(args: Args, cx: &mut AsyncApp) -> rex_client::Result<()> {
    let (rex, mut updates) = Rex::start(Options {
        address: args.socket.as_path().into(),
        name: "dinorex terminal example".into(),
        ..Default::default()
    })?;
    while !rex.state().is_connected() {
        updates.recv().await;
    }
    let (session, block) = match args.block.clone() {
        Some(block) => block,
        None => create(&args, &rex, &mut updates).await?,
    };
    cx.update(|cx| open(args, rex, session, block, updates, cx))
}

async fn create(
    args: &Args,
    rex: &Rex,
    updates: &mut Updates,
) -> rex_client::Result<(SessionId, BlockId)> {
    let spec = if args.command.is_empty() {
        BlockSpec::shell()
    } else {
        let command: Vec<&str> = args.command.iter().map(String::as_str).collect();
        BlockSpec::command(&command)
    };
    let id = rex.create_session(Some("example"), &spec).await?;
    loop {
        if let Some(session) = rex.state().session(&id)
            && let Some(window) = session.windows.first()
            && let Some(block) = window.focused_block.clone()
        {
            return Ok((id, block));
        }
        updates.recv().await;
    }
}

fn open(
    args: Args,
    rex: Rex,
    session: SessionId,
    block: BlockId,
    mut updates: Updates,
    cx: &mut App,
) -> rex_client::Result<()> {
    // To open it a second time.
    eprintln!("--block {} {}", session.as_str(), block.as_str());
    let bounds = Bounds::centered(None, size(px(900.0), px(560.0)), cx);
    let options = WindowOptions {
        window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
        window_background: gpui::WindowBackgroundAppearance::Transparent,
        app_id: Some("dinorex-terminal-example".into()),
        ..Default::default()
    };
    let opened = cx.open_window(options, |window, cx| {
        let view = TerminalView::open(&rex, &session, &block, window, cx);
        let view = view.expect("the client was just started");
        view.update(cx, |view, cx| {
            view.set_inactive(args.inactive, cx);
            view.focus(window, cx);
        });
        cx.new(|cx| Example::new(view, args.stats, cx))
    });
    let window = opened.expect("a window");
    cx.spawn(async move |cx| {
        while let Some(update) = updates.recv().await {
            let Update::Block { event, .. } = update else {
                continue;
            };
            let done = window.update(cx, |example, _, cx| {
                example
                    .view
                    .update(cx, |view, cx| view.block_event(&event, cx));
            });
            if done.is_err() {
                return;
            }
        }
    })
    .detach();
    Ok(())
}

struct Example {
    view: Entity<TerminalView>,
    stats: Option<Stats>,
}

impl Example {
    fn new(view: Entity<TerminalView>, stats: bool, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&view, |_, _, event: &TerminalEvent, _| match event {
            TerminalEvent::Open(target) => eprintln!("open {target:?}"),
            TerminalEvent::PasteFailed(error) => eprintln!("nothing pasted: {error}"),
            _ => {}
        })
        .detach();
        Example {
            view,
            stats: stats.then(Stats::new),
        }
    }
}

impl Example {
    fn listener<A>(
        &self,
        act: impl Fn(&mut TerminalView, &A, &mut Window, &mut Context<TerminalView>) + 'static,
    ) -> impl Fn(&A, &mut Window, &mut App) + 'static {
        let view = self.view.clone();
        move |action, window, cx| view.update(cx, |view, cx| act(view, action, window, cx))
    }
}

impl Render for Example {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let screen = div()
            .size_full()
            .bg(Theme::get(cx).surfaces.pane)
            .pt(px(10.0))
            .on_action(self.listener(|view, _: &Find, window, cx| view.find(window, cx)))
            .on_action(self.listener(|view, _: &FindNext, window, cx| view.find_next(window, cx)))
            .on_action(self.listener(|view, _: &FindPrevious, window, cx| {
                view.find_previous(window, cx);
            }))
            .on_action(self.listener(|view, _: &PreviousPrompt, _, cx| view.previous_prompt(cx)))
            .on_action(self.listener(|view, _: &NextPrompt, _, cx| view.next_prompt(cx)))
            .on_action(self.listener(|view, _: &CopyMode, _, cx| view.enter_copy_mode(cx)));
        match &self.stats {
            Some(stats) => screen
                .child(stats.start())
                .child(self.view.clone())
                .child(stats.end()),
            None => screen.child(self.view.clone()),
        }
    }
}

/// Measures from before the terminal is placed to after it is painted.
#[derive(Clone)]
struct Stats(Rc<Measures>);

struct Measures {
    start: Cell<Instant>,
    second: Cell<Instant>,
    count: Cell<u32>,
    total: Cell<Duration>,
    longest: Cell<Duration>,
}

impl Stats {
    fn new() -> Self {
        Stats(Rc::new(Measures {
            start: Cell::new(Instant::now()),
            second: Cell::new(Instant::now()),
            count: Cell::new(0),
            total: Cell::default(),
            longest: Cell::default(),
        }))
    }

    fn start(&self) -> impl IntoElement {
        let stats = self.0.clone();
        canvas(
            move |_, _, _| stats.start.set(Instant::now()),
            |_, _, _, _| {},
        )
    }

    fn end(&self) -> impl IntoElement {
        let stats = self.0.clone();
        canvas(|_, _, _| {}, move |_, _, _, _| stats.drawn())
    }
}

impl Measures {
    fn drawn(&self) {
        let took = self.start.get().elapsed();
        self.count.set(self.count.get() + 1);
        self.total.set(self.total.get() + took);
        self.longest.set(self.longest.get().max(took));
        if self.second.get().elapsed() < Duration::from_secs(1) {
            return;
        }
        let count = self.count.replace(0);
        let average = self.total.take() / count;
        let longest = self.longest.take();
        self.second.set(Instant::now());
        eprintln!("{count} drawings, {average:.2?} on average, {longest:.2?} at most");
    }
}
