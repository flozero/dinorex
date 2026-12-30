//! The one place that owns the connection to the Rex server.
//!
//! Views keep the `Entity<Core>`, observe it, and draw from [`Core::state`]. Actions go through
//! [`Core::rex`]: the state shows their result at once. News that are not in the state, such as
//! bells or new panes, come as events: subscribe to the entity.

mod activity;
mod balance;
mod closing;
mod emptied;
mod idle_restart;
pub mod kinds;
mod known_programs;
mod layouts;
mod link;
mod marks;
mod news;
pub mod origins;
mod programs;
mod recent;
mod says;
mod screens;
pub mod server;
pub mod server_process;
mod status;
mod tab;
mod titles;

use idle_restart::IdleRestart;
use server::Running;
use server_process::Process;

pub use activity::{Entry, Group};
pub use closing::Concern;
pub use marks::Marks;
pub use news::{News, What};
#[cfg(test)]
pub use status::tests as status_tests;
pub use status::{Activity, Badge, Kind, Report};
pub use tab::Tab;
pub use titles::{Title, short_path};

use crate::failure;
use crate::hosts::{self, HERE, HostId};
use crate::windows;
use dinorex_ui::Settings;
use gpui::{App, AppContext, Context, Entity, EventEmitter, SharedString};
use rex_client::{
    Address, BlockId, BlockSpec, Made, Options, Reopened, Reply, Result, Rex, SessionId, State,
    Update, WindowId,
};
use serde_json::json;
use status::Shown;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant, SystemTime};

/// The server may still be bringing something back when the time for it is over.
const LATE_UNDO: Duration = Duration::from_secs(10);

pub struct Core {
    rex: Rex,
    address: Address,
    host: HostId,
    same_computer: bool,
    state: Arc<State>,
    home: String,
    shell_titles: titles::ShellTitles,
    marks: Marks,
    shown: Shown,
    recent: recent::Recent,
    screens: screens::Screens,
    link: link::Link,
    emptied: emptied::Emptied,
    splits: balance::Splits,
    layouts: layouts::Layouts,
    /// The last ones at the end. For Undo Close.
    closed: Vec<Closed>,
    /// The tabs created here that the server has not answered for.
    created: Vec<WindowId>,
    /// The first id of each tab created here, by the one of the server.
    first_ids: HashMap<WindowId, WindowId>,
    server_start: ServerStart,
    idle_restart: IdleRestart,
    /// The web origins that dinorex has ever given to the server: another one there is of someone
    /// else.
    pub given_origins: Vec<String>,
    /// Whether the app had its chance to open a first session by itself.
    welcomed: bool,
    /// The folder of the command line, until a window opens a tab there.
    pub folder_to_open: Option<PathBuf>,
    /// The onboarding has not opened by itself yet.
    pub is_first_run: bool,
    started: SystemTime,
}

/// Things that were closed together.
struct Closed {
    at: Instant,
    /// The numbers of the requests that the server has not refused.
    requests: Vec<u64>,
}

/// The server that the app starts itself, when the user asks for it.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum ServerStart {
    #[default]
    NotAsked,
    /// The question before a restart is on screen.
    RestartAsked,
    Starting,
    Stopping,
    /// Stopping, then starting.
    Restarting,
    Failed(SharedString),
}

/// Everything but `Update::Changed`, which is a plain notification of the entity.
impl EventEmitter<Update> for Core {}

/// What programs tell the user.
impl EventEmitter<News> for Core {}

/// Runs the line `$2`, or the shell of the user when there is no program `$1`: a mistake in the
/// settings must not take every terminal away.
const OR_SHELL: &str = r#"command -v "$1" > /dev/null && exec sh -c "$2"
echo "Could not find $1, the command of new terminals. This is your shell."
exec "${SHELL:-sh}""#;

/// The program that a line starts. `None` when only a shell can tell.
fn first_program(line: &str) -> Option<&str> {
    let mut words = line.split_whitespace();
    let program = words.find(|word| *word != "exec")?;
    // An option of `exec`: one more word can follow it.
    if program.starts_with('-') {
        return None;
    }
    let is_plain = |letter: char| letter.is_alphanumeric() || "/._+-".contains(letter);
    program.chars().all(is_plain).then_some(program)
}

/// A shell that knows where this app is: `rex app` runs it from there.
fn shell_here(cx: &App) -> BlockSpec {
    static APP: LazyLock<Option<String>> = LazyLock::new(|| {
        let path = std::env::current_exe().ok()?;
        path.into_os_string().into_string().ok()
    });
    // A shell reads the line, as the user would type it.
    let line = Settings::get(cx).shell_command.trim();
    let shell = match (line, first_program(line)) {
        ("", _) => BlockSpec::shell(),
        (_, None) => BlockSpec::command(&["sh", "-c", line]),
        (_, Some(program)) => BlockSpec::command(&["sh", "-c", OR_SHELL, "sh", program, line]),
    };
    match &*APP {
        Some(app) => shell.with_env("REX_APP", app),
        None => shell,
    }
}

impl Core {
    /// The client of the server of this computer.
    pub fn start(options: Options, marks: Marks, cx: &mut App) -> Result<Entity<Self>> {
        let options = Options {
            // No other user can be behind the socket.
            vouched: options.same_computer,
            ..options
        };
        Self::start_host(options, hosts::HERE, marks, cx)
    }

    /// The client of one of the hosts. Several can be there at the same time.
    pub fn start_host(
        options: Options,
        host: HostId,
        marks: Marks,
        cx: &mut App,
    ) -> Result<Entity<Self>> {
        let is_remote = host != hosts::HERE;
        let shown = Shown::new(Settings::get(cx));
        let address = options.address.clone();
        let same_computer = options.same_computer;
        let options = Options {
            peers: hosts::peers(cx),
            ..options
        };
        let (rex, mut updates) = Rex::start(options)?;
        let core = cx.new(|cx| Self {
            state: rex.state(),
            rex,
            address,
            host,
            same_computer,
            // Only this computer has the folders of this user.
            home: match is_remote {
                true => String::new(),
                false => std::env::var("HOME").unwrap_or_default(),
            },
            shell_titles: titles::ShellTitles::new(!Settings::get(cx).generated_titles),
            marks,
            shown,
            recent: Default::default(),
            screens: Default::default(),
            link: Default::default(),
            emptied: Default::default(),
            splits: Default::default(),
            layouts: Default::default(),
            closed: Default::default(),
            created: Default::default(),
            first_ids: Default::default(),
            server_start: Default::default(),
            idle_restart: Default::default(),
            given_origins: Default::default(),
            welcomed: is_remote,
            folder_to_open: None,
            is_first_run: false,
            started: SystemTime::now(),
        });
        core.update(cx, |core, cx| {
            core.cut(cx);
            cx.observe_global::<Settings>(|core, cx| {
                let settings = Settings::get(cx);
                let (shown, titles) = (Shown::new(settings), !settings.generated_titles);
                let titles_before = std::mem::replace(&mut core.shell_titles.are_shown, titles);
                if std::mem::replace(&mut core.shown, shown) != shown || titles_before != titles {
                    cx.notify();
                }
            })
            .detach();
            // The server forgets what this client closed: no session has to wait any more.
            let leave = |core: &mut Self, cx: &mut Context<Self>| {
                core.emptied.let_go();
                core.refresh(cx);
                let rex = core.rex.clone();
                // Once the windows are gone: it can wait for the files of a stopped copy.
                async move {
                    Running::wait_for_all();
                    rex.close()
                }
            };
            cx.on_app_quit(leave).detach();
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

    pub fn address(&self) -> &Address {
        &self.address
    }

    pub fn host(&self) -> &HostId {
        &self.host
    }

    pub fn rex(&self) -> &Rex {
        &self.rex
    }

    /// Runs an action of the server. Its result is in the state at once. The user hears about a
    /// refusal.
    pub fn act<T>(
        &mut self,
        cx: &mut Context<Self>,
        action: impl FnOnce(&Rex) -> Result<T>,
    ) -> Option<T> {
        let result = self.try_act(cx, action);
        result.inspect_err(|error| failure::tell(error, cx)).ok()
    }

    /// The same for what the user would not miss, such as the focus.
    pub fn try_act<T>(
        &mut self,
        cx: &mut Context<Self>,
        action: impl FnOnce(&Rex) -> Result<T>,
    ) -> Result<T> {
        let result = action(&self.rex);
        self.refresh(cx);
        result
    }

    /// Notes that these things of a session were closed together, to bring them back together.
    /// `requests` has the numbers that the client gave.
    pub fn note_closed(&mut self, session: &SessionId, requests: Vec<u64>, cx: &mut Context<Self>) {
        let at = Instant::now();
        self.closed.push(Closed { at, requests });
        cx.notify();
        let limit = Settings::get(cx).undo_close_limit + LATE_UNDO;
        let until = cx.background_executor().now() + limit;
        self.emptied.keep(session.clone(), until);
        let over = cx.background_executor().timer(limit);
        cx.spawn(async move |core, cx| {
            over.await;
            // It fails only when the app is closing.
            let _ = core.update(cx, |core, cx| core.refresh(cx));
        })
        .detach();
    }

    /// When what `undo_close` brings back next was closed.
    pub fn last_close(&self) -> Option<Instant> {
        Some(self.closed.last()?.at)
    }

    /// Brings back what was closed last. One answer for each thing.
    pub fn undo_close(&mut self, cx: &mut Context<Self>) -> Vec<Reply<Reopened>> {
        let limit = Settings::get(cx).undo_close_limit;
        self.closed.retain(|closed| closed.at.elapsed() < limit);
        // The server may still have something that was closed without this app noting it.
        let last = self.closed.pop();
        let count = last.map_or(1, |closed| closed.requests.len());
        cx.notify();
        (0..count).map(|_| self.rex.undo_close()).collect()
    }

    /// The server did not close this: undoing would bring back something older instead.
    fn forget_close(&mut self, request: u64) {
        for closed in &mut self.closed {
            closed.requests.retain(|other| *other != request);
        }
        self.closed.retain(|closed| !closed.requests.is_empty());
    }

    /// Opens a tab at the end of the session, in the folder of this pane.
    pub fn new_tab(
        &mut self,
        session: &SessionId,
        beside: Option<&BlockId>,
        cx: &mut Context<Self>,
    ) {
        self.open_tab(session, &self.shell_beside(beside, cx), cx);
    }

    pub fn open_tab(&mut self, session: &SessionId, spec: &BlockSpec, cx: &mut Context<Self>) {
        let created = self.act(cx, |rex| rex.new_window(session, spec, true));
        self.created.extend(created.map(|(tab, _)| tab));
    }

    /// Gives a pane a tab of its own. It has a pending id until the server answers.
    pub fn pane_to_tab(
        &mut self,
        from: &SessionId,
        pane: &BlockId,
        to: &SessionId,
        before: Option<&WindowId>,
        cx: &mut Context<Self>,
    ) -> Option<WindowId> {
        let tab = self.act(cx, |rex| rex.carry_block_out(from, pane, to, before, true))?;
        if tab.is_pending() {
            self.created.push(tab.clone());
        }
        Some(tab)
    }

    /// The shell of new terminals. Another computer has its own programs and folders, and does not
    /// learn the ones of this computer.
    pub fn shell(&self, cx: &App) -> BlockSpec {
        match self.same_computer {
            true => shell_here(cx),
            false => BlockSpec::shell(),
        }
    }

    /// A shell in the folder of this pane.
    pub fn shell_beside(&self, block: Option<&BlockId>, cx: &App) -> BlockSpec {
        match block.and_then(|block| self.folder(block)) {
            Some(folder) => self.shell(cx).in_folder(&folder),
            None => self.shell(cx),
        }
    }

    /// Whether the server is on this computer.
    pub fn is_same_computer(&self) -> bool {
        self.same_computer
    }

    pub fn short_folder(&self, block: &BlockId) -> Option<SharedString> {
        let folder = self.folder(block)?;
        Some(short_path(&folder, &self.home).into())
    }

    /// Where a pane is.
    pub fn folder(&self, block: &BlockId) -> Option<String> {
        titles::folder(self.state.blocks.get(block)?)
    }

    /// The user sees these panes: their results are no longer news. `before`: the ones that were
    /// on screen a moment ago.
    pub fn show(&mut self, panes: &[BlockId], before: &[BlockId], cx: &mut Context<Self>) {
        let mut changed = false;
        for pane in panes {
            changed |= self.marks.see(pane);
            changed |= !before.contains(pane) && self.marks.visit(pane);
        }
        if changed {
            self.marks_changed(cx);
        }
    }

    /// The user is in this pane.
    pub fn visit(&mut self, pane: &BlockId) {
        self.recent.visit(pane);
    }

    /// To sort by: of these panes, how long ago the user was in one. 0 is now.
    pub fn last_use<'a>(&self, panes: impl Iterator<Item = &'a rex_client::Block>) -> usize {
        let uses = panes.map(|pane| self.recent.last_use(&pane.id));
        uses.min().unwrap_or(usize::MAX)
    }

    pub fn marks(&self) -> &Marks {
        &self.marks
    }

    /// Lets the user mark panes and tabs, and take results out of Activity.
    pub fn mark(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Marks)) {
        change(&mut self.marks);
        self.marks_changed(cx);
    }

    fn marks_changed(&self, cx: &mut Context<Self>) {
        cx.notify();
        // It reads this entity.
        cx.defer(windows::save);
    }

    /// True the first time only, whatever window asks.
    pub fn welcome(&mut self) -> bool {
        !std::mem::replace(&mut self.welcomed, true)
    }

    pub fn server_start(&self) -> &ServerStart {
        &self.server_start
    }

    pub fn start_server(&mut self, cx: &mut Context<Self>) {
        let options = self.next_options(None, cx);
        let start = move |socket: &Path| server::start(socket, &options);
        self.run_server(ServerStart::Starting, start, cx);
    }

    /// Asks before, or takes the question back.
    pub fn ask_restart(&mut self, asked: bool, cx: &mut Context<Self>) {
        self.server_start = match asked {
            true => ServerStart::RestartAsked,
            false => ServerStart::NotAsked,
        };
        cx.notify();
    }

    pub fn restart_server(&mut self, cx: &mut Context<Self>) {
        let (given, allowed) = self.give_origins(cx);
        // It fails at once without a connection.
        let status = self.rex.call("server.status", json!({}));
        let is_here = self.same_computer;
        let restart = move |socket: &Path| {
            let running = status.wait().ok().filter(|_| is_here);
            let running = running.and_then(|status| status["pid"].as_u64()?.try_into().ok());
            let options = running.and_then(|pid| Process::read(pid)?.options(socket));
            let options = origins::next(options, &given, &allowed);
            server::restart(running, socket, &options)
        };
        self.run_server(ServerStart::Restarting, restart, cx);
    }

    /// Notes that the next server gets the origins of the user. Returns `given_origins`, and them.
    fn give_origins(&mut self, cx: &mut Context<Self>) -> (Vec<String>, Vec<String>) {
        let allowed = origins::allowed(Settings::get(cx));
        for origin in &allowed {
            if !self.given_origins.contains(origin) {
                self.given_origins.push(origin.clone());
            }
        }
        // It reads this entity.
        cx.defer(windows::save);
        (self.given_origins.clone(), allowed)
    }

    /// How the next server starts. `now`: the options of the one that runs.
    fn next_options(&mut self, now: Option<Vec<String>>, cx: &mut Context<Self>) -> Vec<String> {
        let (given, allowed) = self.give_origins(cx);
        origins::next(now, &given, &allowed)
    }

    pub fn stop_server(&mut self, cx: &mut Context<Self>) {
        let stop = |socket: &Path| server::stop(socket).map(|()| None);
        self.run_server(ServerStart::Stopping, stop, cx);
    }

    fn run_server(
        &mut self,
        meanwhile: ServerStart,
        command: impl FnOnce(&Path) -> server::Done + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        // Only a server of this computer can be started from here. The socket of another host
        // leads elsewhere.
        let Address::Socket(socket) = self.address.clone() else {
            return;
        };
        if self.host != HERE {
            return;
        }
        self.server_start = meanwhile;
        cx.notify();
        let running = Running::new();
        let start = cx.background_spawn(async move {
            let done = command(&socket);
            drop(running);
            done
        });
        cx.spawn(async move |core, cx| {
            let result = start.await;
            // It fails only when the app is closing.
            let _ = core.update(cx, |core, cx| {
                core.server_start = match result {
                    Ok(news) => {
                        if let Some(news) = news {
                            failure::say(failure::sentence(news), cx);
                        }
                        ServerStart::NotAsked
                    }
                    // It still runs, so nothing else in the window would say it.
                    Err(message) if core.state.is_connected() => {
                        failure::say(failure::sentence(message), cx);
                        ServerStart::NotAsked
                    }
                    Err(message) => ServerStart::Failed(message.into()),
                };
                core.idle_restart = IdleRestart::Over;
                core.rex.retry_now();
                cx.notify();
            });
        })
        .detach();
    }

    fn receive(&mut self, update: Update, cx: &mut Context<Self>) {
        if let Update::Failed { id, .. } = update {
            self.forget_close(id);
        }
        self.refresh(cx);
        match &update {
            Update::Changed => return,
            Update::Created { .. } => {}
            Update::Failed { action, error, .. } if failure::matters(action, error) => {
                failure::tell(error, cx)
            }
            Update::Block { block, event, .. } => self.hear(block, event, cx),
            _ => {}
        }
        cx.emit(update);
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.state, self.rex.state());
        // One that stops still answers for a moment.
        let stops = matches!(
            self.server_start,
            ServerStart::Stopping | ServerStart::Restarting
        );
        if self.state.is_connected() && !stops {
            self.server_start = ServerStart::NotAsked;
        }
        self.restart_if_idle(cx);
        self.name_tabs();
        self.shell_titles.update(&self.state);
        self.follow_programs(&before, cx);
        self.recent.update(&self.state);
        self.screens.update(&self.state);
        self.follow_link(cx);
        if self.screens.starts_over(&self.state) {
            self.saw_everything(cx);
        }
        if Settings::get(cx).close_empty_sessions {
            let now = cx.background_executor().now();
            for session in self.emptied.update(&before, &self.state, now) {
                self.close_empty(&session);
            }
        }
        cx.notify();
    }

    /// Its last tab has closed, here or by itself.
    fn close_empty(&mut self, session: &SessionId) {
        // Another client may close it too: the refusal does not matter.
        let _ = self.rex.close_session(session, std::time::Duration::ZERO);
        self.state = self.rex.state();
    }

    /// Remembers what the tabs created here became, so that each one goes on as the same tab.
    fn name_tabs(&mut self) {
        for tab in std::mem::take(&mut self.created) {
            match self.rex.made_window(&tab) {
                Made::Waiting => self.created.push(tab),
                Made::As(id) => drop(self.first_ids.insert(id, tab)),
                Made::Refused => {}
            }
        }
    }

    /// The name of an element about this id: another host can have the same one.
    pub fn unique(&self, id: impl std::fmt::Display) -> SharedString {
        match self.host == hosts::HERE {
            true => id.to_string().into(),
            false => format!("{}/{id}", self.host).into(),
        }
    }

    fn key(&self, window: &WindowId) -> SharedString {
        self.unique(self.first_ids.get(window).unwrap_or(window))
    }
}

#[cfg(test)]
mod shell_tests {
    use super::first_program;

    #[test]
    fn the_program_of_a_line() {
        for line in ["fish", "fish -l", "exec fish -l"] {
            assert_eq!(first_program(line), Some("fish"), "{line}");
        }
        for line in [
            "exec -l zsh",
            "exec -a name fish",
            "A=1 fish",
            "'my shell' -l",
            "",
        ] {
            assert_eq!(first_program(line), None, "{line}");
        }
    }
}
