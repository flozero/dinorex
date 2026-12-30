//! Helpers to drive a client and to wait for what it says.

use std::path::Path;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use rex_client::*;

const PATIENCE: Duration = Duration::from_secs(30);

pub struct Client {
    pub rex: Rex,
    updates: Receiver<Update>,
}

impl Client {
    pub fn connect(socket: &Path) -> Self {
        Self::with_revision(socket, API_REVISION)
    }

    pub fn with_revision(socket: &Path, api_revision: u32) -> Self {
        Self::with(Options {
            address: socket.into(),
            api_revision,
            ..Options::default()
        })
    }

    /// As if the server ran on another computer: files are copied.
    pub fn far(socket: &Path) -> Self {
        Self::with(Options {
            address: socket.into(),
            same_computer: false,
            ..Options::default()
        })
    }

    /// Many tests cut the connection many times: it comes back sooner than for a user.
    fn with(options: Options) -> Self {
        let waits = Waits {
            first: Duration::from_millis(50),
            longest: Duration::from_millis(250),
            ..Waits::default()
        };
        let client = Self::start(Options { waits, ..options });
        client.wait("the connection", State::is_connected);
        client
    }

    /// Does not wait for the connection.
    pub fn start(options: Options) -> Self {
        let options = Options {
            name: "live test".into(),
            ..options
        };
        let (rex, mut updates) = Rex::start(options).unwrap();
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            while let Some(update) = updates.blocking_recv() {
                if sender.send(update).is_err() {
                    return;
                }
            }
        });
        Client {
            rex,
            updates: receiver,
        }
    }

    #[track_caller]
    pub fn wait(&self, what: &str, done: impl Fn(&State) -> bool) {
        let end = Instant::now() + PATIENCE;
        while !done(&self.rex.state()) {
            let state = self.rex.state();
            assert!(
                Instant::now() < end,
                "waited for {what}. Failed: {:?}. State: {state:?}",
                failed()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The next update that `pick` wants. Skips the others.
    #[track_caller]
    pub fn update<T>(&self, what: &str, pick: impl Fn(Update) -> Option<T>) -> T {
        let end = Instant::now() + PATIENCE;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match self.updates.recv_timeout(left) {
                Ok(update) => {
                    if let Some(found) = pick(update) {
                        return found;
                    }
                }
                Err(_) => panic!("no update for {what}"),
            }
        }
    }

    /// An update that is already there.
    pub fn waiting_update(&self) -> Option<Update> {
        self.updates.try_recv().ok()
    }

    #[track_caller]
    pub fn block_event<T>(&self, what: &str, pick: impl Fn(BlockEvent) -> Option<T>) -> T {
        self.update(what, |update| match update {
            Update::Block { event, .. } => pick(event),
            _ => None,
        })
    }

    /// A new session with one block, once it is in the state.
    pub fn session(&self, label: &str, block: &BlockSpec) -> (SessionId, BlockId) {
        let session = self.rex.create_session(Some(label), block).wait().unwrap();
        self.wait("the new session", |state| state.session(&session).is_some());
        let view = self.view(&session);
        let block = view.windows[0].focused_block.clone().unwrap();
        (session, block)
    }

    pub fn view(&self, session: &SessionId) -> Session {
        let state = self.rex.state();
        Session::clone(state.session(session).expect("no such session"))
    }

    /// The view the server has now, whatever the client believes.
    pub fn server_view(&self, session: &SessionId) -> Session {
        let arguments = serde_json::json!({ "session_id": session });
        let view = self.rex.call("session.view", arguments).wait().unwrap();
        serde_json::from_value(view).unwrap()
    }
}

/// A command that writes this with `printf`, then waits.
pub fn printing(text: &str) -> BlockSpec {
    BlockSpec::command(&["sh", "-c", &format!("sleep 0.3; printf '{text}'; exec cat")])
}

/// Reads a stream until its text contains `needle`, which can be in the snapshot already. Gives what came before the text and the text.
#[track_caller]
pub fn read_until(stream: &mut TerminalStream, needle: &str) -> (Vec<TerminalOutput>, String) {
    let mut others = Vec::new();
    let mut text = Vec::new();
    loop {
        match next(stream) {
            TerminalOutput::Bytes(bytes) => text.extend_from_slice(&bytes),
            other => {
                let is_there = matches!(&other, TerminalOutput::Snapshot(bytes)
                    if memchr::memmem::find(bytes, needle.as_bytes()).is_some());
                others.push(other);
                if is_there {
                    return (others, String::new());
                }
            }
        }
        if memchr::memmem::find(&text, needle.as_bytes()).is_some() {
            return (others, String::from_utf8_lossy(&text).into_owned());
        }
    }
}

/// The next part of the stream, with a limit on the wait.
#[track_caller]
pub fn next(stream: &mut TerminalStream) -> TerminalOutput {
    let end = Instant::now() + PATIENCE;
    loop {
        if let Some(output) = stream.try_recv() {
            return output;
        }
        assert!(Instant::now() < end, "nothing came from the stream");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The last requests that got no good answer, of every client of these tests.
fn failed() -> Vec<Exchange> {
    let mut last = exchanges();
    last.retain(|exchange| exchange.error.is_some());
    last
}
