//! The handle the app keeps.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::runtime::Runtime;
use tokio::sync::{mpsc, oneshot};

use crate::address::Address;
use crate::chain::Step;
use crate::dial::{Dialer, Programs, Way};
use crate::outbox::Task;
use crate::peers::Peers;
use crate::shared::{Shared, Update};
use crate::state::State;
use crate::sync::read_again;
use crate::{Error, Result, connection, outbox};

/// The API revision this client is written for.
pub const API_REVISION: u32 = 69;
/// How long closing waits for the last actions, then for the server.
const CLOSE_TIMEOUT: Duration = Duration::from_millis(250);
/// How long closing waits for what the stopped copies have to remove: many files, or a slow disk.
/// The next copy to the same folder removes what is left after that.
const CLEAN_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug)]
pub struct Options {
    pub address: Address,
    /// For the addresses that need another program, such as `ssh`.
    pub programs: Programs,
    /// Shown to people in the server's list of clients.
    pub name: String,
    pub version: String,
    /// The server runs on this computer. Then a dropped file is a path: nothing is copied.
    pub same_computer: bool,
    pub peers: Peers,
    /// The `host_id` that the server must have. With another one, the connection ends in
    /// [`Error::OtherServer`]. Empty: not known yet, or a server without id. `None`: any will do.
    pub expects: Option<String>,
    /// See [`Rex::vouch`].
    pub vouched: bool,
    /// False for a client that never connects: it only stands for a server that is not connected.
    pub connects: bool,
    /// The newest revision to use. Lower it only to test what an older server gives.
    pub api_revision: u32,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            address: crate::socket::default_socket().into(),
            programs: Programs::default(),
            name: "dinorex".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            same_computer: true,
            peers: Peers::default(),
            expects: None,
            vouched: false,
            connects: true,
            api_revision: API_REVISION,
        }
    }
}

/// A client of a Rex server. Cheap to clone. Dropping the last one closes the client.
#[derive(Clone)]
pub struct Rex {
    pub(crate) shared: Arc<Shared>,
    /// What the requests of this handle belong to.
    pub(crate) chain: Option<Step>,
    client: Arc<Client>,
}

struct Client {
    shared: Arc<Shared>,
    runtime: Option<Runtime>,
    ended: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}

impl Rex {
    /// Starts the client on its own threads and returns at once. It connects on its own, and
    /// connects again each time the server goes away.
    pub fn start(options: Options) -> Result<(Rex, Updates)> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("rex-client")
            .enable_all()
            .build()?;
        let (update_sender, updates) = mpsc::unbounded_channel();
        let (outbox, ops) = mpsc::unbounded_channel();
        let shared = Arc::new(Shared::new(
            runtime.handle().clone(),
            Dialer::new(options.address.clone(), options.programs.clone()),
            options.same_computer,
            options.peers.clone(),
            options.expects.clone(),
            update_sender,
            outbox,
        ));
        shared.vouched.store(options.vouched, Ordering::Relaxed);
        shared.peers.join(&shared);
        let (end, ended) = std::sync::mpsc::channel();
        runtime.spawn(outbox::run(shared.clone(), ops));
        // Listens from now on, so a client closed right after its start is closed too.
        let closing = shared.closing.subscribe();
        if !options.connects {
            shared.closing.send_replace(true);
        }
        let connection = connection::run(shared.clone(), options, closing);
        runtime.spawn(async move {
            connection.await;
            let _ = end.send(());
        });
        let updates = Updates {
            receiver: updates,
            change_queued: shared.change_queued.clone(),
        };
        let client = Client {
            shared: shared.clone(),
            runtime: Some(runtime),
            ended: ended.into(),
        };
        let client = Arc::new(client);
        let rex = Rex {
            shared,
            chain: None,
            client,
        };
        Ok((rex, updates))
    }

    /// What the server has, with our changes already in it. Takes no time: call it at each draw.
    pub fn state(&self) -> Arc<State> {
        self.shared.model().state()
    }

    /// This is the server that the user wants at this address: see [`Error::OtherServer`].
    pub fn expect(&self, host_id: String) {
        *crate::shared::lock(&self.shared.expects) = Some(host_id);
        self.shared.retry.notify_one();
    }

    /// Whether this is really the server of the id that it gives. Any server can give any id: only
    /// with the word of the user do the blocks that other servers have there go straight to it.
    pub fn vouch(&self, vouched: bool) {
        self.shared.vouched.store(vouched, Ordering::Relaxed);
    }

    /// Whether the server answered with HTTPS.
    pub fn has_https(&self) -> bool {
        matches!(self.shared.dialer.way(), Some(Way::Web(site)) if site.secure)
    }

    /// Tries to connect now instead of at the next attempt.
    pub fn retry_now(&self) {
        self.shared.retry.notify_one();
    }

    /// Reads every session again, or tries to connect now.
    pub fn refresh(&self) {
        let shared = self.shared.clone();
        self.shared.runtime.spawn(async move {
            match shared.link() {
                Ok(link) => read_again(&shared, &link.control).await,
                Err(_) => shared.retry.notify_one(),
            }
        });
    }

    /// Leaves the server: our blocks go to the other clients at once, and copies stop. Waits less
    /// than a second, or up to ten more when a download has many files to remove. Dropping the last
    /// `Rex` does the same.
    pub fn close(&self) {
        self.client.close();
    }

    /// Runs the call on the client's threads and gives a future any executor can wait for.
    pub(crate) fn spawn<T: Send + 'static>(
        &self,
        call: impl Future<Output = Result<T>> + Send + 'static,
    ) -> Reply<T> {
        let (sender, receiver) = oneshot::channel();
        self.shared.runtime.spawn(async move {
            let _ = sender.send(call.await);
        });
        Reply(receiver)
    }
}

impl Client {
    fn close(&self) {
        // Lets the last actions leave first. A second call finds the channel closed, and returns
        // at once.
        self.shared.transfers.stop();
        crate::helper::close_all(&self.shared);
        let _ = self.shared.outbox.send(Task::Close);
        let ended = crate::shared::lock(&self.ended);
        if ended.recv_timeout(CLOSE_TIMEOUT) == Err(RecvTimeoutError::Timeout) {
            self.shared.closing.send_replace(true);
            let _ = ended.recv_timeout(CLOSE_TIMEOUT);
        }
        self.shared.transfers.wait(CLEAN_TIMEOUT);
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.close();
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

/// The news of the client, for one reader.
pub struct Updates {
    receiver: mpsc::UnboundedReceiver<Update>,
    change_queued: Arc<AtomicBool>,
}

impl Updates {
    /// Waits for the next update. Works on any executor. `None` when the client is gone.
    pub async fn recv(&mut self) -> Option<Update> {
        let update = self.receiver.recv().await;
        self.read(update)
    }

    /// The same, for a thread of its own.
    pub fn blocking_recv(&mut self) -> Option<Update> {
        let update = self.receiver.blocking_recv();
        self.read(update)
    }

    fn read(&self, update: Option<Update>) -> Option<Update> {
        if update == Some(Update::Changed) {
            // Before the reader looks at the state, so a change from now on is told again.
            self.change_queued.store(false, Ordering::Release);
        }
        update
    }
}

/// The answer to a question. It is a future for any executor. The call goes on if it is dropped.
pub struct Reply<T>(oneshot::Receiver<Result<T>>);

impl<T> Reply<T> {
    pub(crate) fn new(answer: oneshot::Receiver<Result<T>>) -> Self {
        Reply(answer)
    }

    /// Waits for the answer on this thread. Do not call it on the thread that draws.
    pub fn wait(self) -> Result<T> {
        self.0.blocking_recv().unwrap_or(Err(Error::Closed))
    }
}

impl<T> Future for Reply<T> {
    type Output = Result<T>;

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let answer = Pin::new(&mut self.0).poll(context);
        answer.map(|answer| answer.unwrap_or(Err(Error::Closed)))
    }
}
