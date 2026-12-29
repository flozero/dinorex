//! The one place that owns the connection to the Rex server.
//!
//! Views keep the `Entity<Core>`, observe it, and draw from [`Core::state`]. Actions go through
//! [`Core::rex`]: the state shows their result at once. News that are not in the state, such as
//! bells or new panes, come as events: subscribe to the entity.

mod programs;
mod server;
mod tab;
mod titles;

pub use tab::{Activity, Badge, Tab};
pub use titles::Title;

use gpui::{App, AppContext, Context, Entity, EventEmitter, SharedString};
use rex_client::{
    BlockId, BlockSpec, Options, Result, Rex, SessionId, State, Update, Window, WindowId,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

pub struct Core {
    rex: Rex,
    socket: PathBuf,
    state: Arc<State>,
    home: String,
    shell_titles: titles::ShellTitles,
    seen: tab::Seen,
    /// The first id of each window created here, by its pending block, then by its final id.
    created: HashMap<BlockId, WindowId>,
    first_ids: HashMap<WindowId, WindowId>,
    server_start: ServerStart,
}

/// The server that the app starts itself, when the user asks for it.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum ServerStart {
    #[default]
    NotAsked,
    Starting,
    Failed(SharedString),
}

/// Everything but `Update::Changed`, which is a plain notification of the entity.
impl EventEmitter<Update> for Core {}

impl Core {
    pub fn start(cx: &mut App) -> Result<Entity<Self>> {
        let options = Options::default();
        let socket = options.socket.clone();
        let (rex, mut updates) = Rex::start(options)?;
        let core = cx.new(|_| Self {
            state: rex.state(),
            rex,
            socket,
            home: std::env::var("HOME").unwrap_or_default(),
            shell_titles: Default::default(),
            seen: Default::default(),
            created: Default::default(),
            first_ids: Default::default(),
            server_start: Default::default(),
        });
        let weak = core.downgrade();
        cx.spawn(async move |cx| {
            while let Some(update) = updates.recv().await {
                if weak
                    .update(cx, |core, cx| core.receive(update, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Ok(core)
    }

    pub fn state(&self) -> &Arc<State> {
        &self.state
    }

    pub fn rex(&self) -> &Rex {
        &self.rex
    }

    /// Runs an action of the server. Its result is in the state at once.
    pub fn act<T>(
        &mut self,
        cx: &mut Context<Self>,
        action: impl FnOnce(&Rex) -> Result<T>,
    ) -> Option<T> {
        let result = action(&self.rex);
        self.refresh(cx);
        match result {
            Ok(value) => Some(value),
            Err(error) => {
                eprintln!("dinorex: {error}");
                None
            }
        }
    }

    /// Opens a tab at the end of the session, in the folder of its focused pane.
    pub fn new_tab(&mut self, session: &SessionId, cx: &mut Context<Self>) {
        let window = self
            .state
            .session(session)
            .and_then(|session| session.active());
        let focused = window.and_then(|window| window.focused_block.clone());
        let spec = self.shell_beside(focused.as_ref());
        let created = self.act(cx, |rex| rex.new_window(session, &spec, true));
        if let Some((window, block)) = created {
            self.created.insert(block, window);
        }
    }

    /// A shell in the folder of this pane.
    pub fn shell_beside(&self, block: Option<&BlockId>) -> BlockSpec {
        let status = block.and_then(|block| self.state.blocks.get(block));
        match status.and_then(|status| titles::folder(status)) {
            Some(folder) => BlockSpec::shell().in_folder(&folder),
            None => BlockSpec::shell(),
        }
    }

    /// The panes of this window are on screen: their results are no longer news.
    pub fn show(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.seen.show(window, &self.state) {
            cx.notify();
        }
    }

    pub fn server_start(&self) -> &ServerStart {
        &self.server_start
    }

    pub fn start_server(&mut self, cx: &mut Context<Self>) {
        self.server_start = ServerStart::Starting;
        let socket = self.socket.clone();
        cx.notify();
        let start = cx.background_spawn(async move { server::start(&socket) });
        cx.spawn(async move |core, cx| {
            let result = start.await;
            // It fails only when the app is closing.
            let _ = core.update(cx, |core, cx| {
                core.server_start = match result {
                    Ok(()) => ServerStart::NotAsked,
                    Err(message) => ServerStart::Failed(message.into()),
                };
                core.rex.retry_now();
                cx.notify();
            });
        })
        .detach();
    }

    fn receive(&mut self, update: Update, cx: &mut Context<Self>) {
        self.refresh(cx);
        match &update {
            Update::Changed => return,
            Update::Created { pending, block } => self.name(pending, block),
            Update::Failed { action, error } => eprintln!("dinorex: {action}: {error}"),
            Update::Block { .. } => {}
        }
        cx.emit(update);
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.state = self.rex.state();
        self.shell_titles.update(&self.state);
        self.seen.update(&self.state);
        cx.notify();
    }

    /// Remembers which window a pending one became, so that its tab goes on as the same tab.
    fn name(&mut self, pending: &BlockId, block: &BlockId) {
        let Some(first) = self.created.remove(pending) else {
            return;
        };
        let session = self.state.session_of(block);
        if let Some(window) = session.and_then(|session| session.window_of(block)) {
            self.first_ids.insert(window.id.clone(), first);
        }
    }

    fn key(&self, window: &WindowId) -> SharedString {
        let first = self.first_ids.get(window).unwrap_or(window);
        first.as_str().to_owned().into()
    }
}
