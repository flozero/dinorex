//! Keeps a tunnel going.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio::time::sleep;

use super::local::{self, Listener, Stream};
use super::relay::relay;
use super::{Route, Target, TunnelPhase, TunnelState, dial_options, listen_options};
use crate::data::{BYTES_PROTOCOL, Data};
use crate::helper::Helper;
use crate::ids::*;
use crate::shared::{Link, Shared, lock};
use crate::watchers::{CONNECTION, News};
use crate::{Error, Result};

const DIAL_FLAVOR: &str = "com.superlogical.tunnel.dial";
const LISTEN_FLAVOR: &str = "com.superlogical.tunnel.listen";
/// Each connection takes two files of the 1024 that a program can have open. The next ones wait
/// in the queue of the system or of the server.
const MAX_CONNECTIONS: usize = 200;
/// How long to wait before asking again for a block that was not given back.
const AGAIN: Duration = Duration::from_secs(1);

/// This end of a tunnel.
enum End {
    /// Programs of this computer connect to it.
    Listens(Listener),
    /// It connects to this.
    Connects(Target),
}

struct Running {
    helper: Arc<Helper>,
    end: End,
    news: UnboundedReceiver<News>,
    connections: JoinSet<Result<()>>,
    state: watch::Sender<TunnelState>,
}

/// Opens both ends, then serves the tunnel until `closed` or until its block is closed.
pub(super) async fn start(
    shared: &Arc<Shared>,
    session: &SessionId,
    route: Route,
    mut closed: watch::Receiver<()>,
) -> Result<watch::Receiver<TunnelState>> {
    let (flavor, options, end) = match route {
        Route::ToServer { listen, target } => {
            let listener = Listener::open(&listen).await?;
            let options = dial_options(&target, &listener.address()?)?;
            (DIAL_FLAVOR, options, End::Listens(listener))
        }
        Route::FromServer { listen, target } => {
            let options = listen_options(&listen, &target)?;
            (LISTEN_FLAVOR, options, End::Connects(target))
        }
        Route::SshAgent(path) => {
            let target = Target::Socket(path);
            let options = json!({"ssh_agent": true, "client_target": target.to_string()});
            (LISTEN_FLAVOR, options, End::Connects(target))
        }
    };
    let helper = Helper::new(shared, session, flavor, options).await?;
    let news = lock(&shared.watchers).watch(&helper.block);
    let address = match &end {
        End::Listens(listener) => listener.address()?,
        End::Connects(_) => address(&helper).await?,
    };
    let (state, follow) = watch::channel(TunnelState {
        address,
        connections: 0,
        last_error: None,
        phase: TunnelPhase::Open,
    });
    let mut running = Running {
        helper: Arc::new(helper),
        end,
        news,
        connections: JoinSet::new(),
        state,
    };
    shared.runtime.spawn(async move {
        tokio::select! {
            _ = running.serve() => {}
            // The sender only goes away.
            _ = closed.changed() => {}
        }
        running.connections.abort_all();
        running.set(|state| {
            state.connections = 0;
            state.phase = TunnelPhase::Closed;
        });
    });
    Ok(follow)
}

async fn address(helper: &Helper) -> Result<String> {
    #[derive(Deserialize)]
    struct Info {
        address: String,
    }
    let info: Info = helper.call("info", json!({})).await?;
    Ok(info.address)
}

impl Running {
    async fn serve(&mut self) {
        let mut links = self.helper.shared.link.subscribe();
        // The first pass checks that the block is ours.
        links.mark_changed();
        loop {
            let has_room = self.connections.len() < MAX_CONNECTIONS;
            tokio::select! {
                Some(done) = self.connections.join_next() => self.count(done.unwrap_or(Ok(()))),
                stream = accept(&self.end), if has_room => match stream {
                    Ok(stream) => self.dial(stream),
                    Err(error) => {
                        // Too many open files, most often: some will close.
                        self.count(Err(Error::Unable(error.kind().to_string())));
                        sleep(Duration::from_millis(200)).await;
                    }
                },
                news = self.news.recv(), if has_room => match news {
                    Some((name, payload)) if name == CONNECTION => self.connect(payload),
                    Some(_) => {}
                    // The block was closed.
                    None => return,
                },
                changed = links.changed() => {
                    let link = links.borrow_and_update().clone();
                    if changed.is_err() || !self.follow(link).await {
                        return;
                    }
                }
            }
        }
    }

    /// Notes that the server left or came back. Returns false when the block did not.
    async fn follow(&mut self, link: Option<Link>) -> bool {
        let Some(link) = link else {
            self.set(|state| state.phase = TunnelPhase::Waiting);
            return true;
        };
        // Only the owner of the block can use it, and a server that was restarted forgets it.
        let request = json!({
            "session_id": self.helper.session, "block_ids": [self.helper.block], "mode": "request",
        });
        loop {
            let back = async {
                link.control.call("session.own_block", &request).await?;
                // The server takes another free port when it starts again.
                match self.end {
                    End::Listens(_) => Ok(None),
                    End::Connects(_) => address(&self.helper).await.map(Some),
                }
            };
            match back.await {
                Ok(address) => {
                    self.set(|state| {
                        state.phase = TunnelPhase::Open;
                        if let Some(address) = address {
                            state.address = address;
                        }
                    });
                    return true;
                }
                // The next link comes when it is back.
                Err(error) if error.is_connection() => return true,
                Err(error) => {
                    let is_gone = is_gone(&error);
                    self.count(Err(error));
                    if is_gone {
                        return false;
                    }
                    sleep(AGAIN).await;
                }
            }
        }
    }

    /// A program of this computer connected: the server connects to the target.
    fn dial(&mut self, stream: Stream) {
        let helper = self.helper.clone();
        self.connections.spawn(async move {
            let links = helper.shared.link.subscribe();
            let data = open(&helper, &new_connection()?).await?;
            relay(data, stream, links).await
        });
        self.count(Ok(()));
    }

    /// Someone connected on the server: this computer connects to the target.
    fn connect(&mut self, payload: Value) {
        #[derive(Deserialize)]
        struct Asked {
            #[serde(rename = "ref")]
            data: String,
            client: ClientId,
        }
        let (Ok(asked), End::Connects(target)) = (Asked::deserialize(payload), &self.end) else {
            return;
        };
        let state = self.helper.shared.model().state();
        let ours = state.server.as_ref().map(|server| &server.client_id);
        if ours != Some(&asked.client) {
            return;
        }
        let (helper, target) = (self.helper.clone(), target.clone());
        self.connections.spawn(async move {
            let links = helper.shared.link.subscribe();
            let (data, stream) = tokio::join!(open(&helper, &asked.data), local::connect(&target));
            // Without a target, dropping the stream tells the one who connected.
            relay(data?, stream?, links).await
        });
        self.count(Ok(()));
    }

    fn count(&self, last: Result<()>) {
        let connections = self.connections.len();
        self.set(|state| {
            state.connections = connections;
            if let Err(error) = last {
                log::info!("a connection of a tunnel failed: {error}");
                state.last_error = Some(error);
            }
        });
    }

    fn set(&self, change: impl FnOnce(&mut TunnelState)) {
        self.state.send_modify(change);
    }
}

/// The server answered that the block is not there. Any other error can pass, such as a server that
/// is slow just after its start.
fn is_gone(error: &Error) -> bool {
    matches!(
        error.code(),
        Some("bad_request" | "not_found" | "session_not_found" | "method_not_found")
    )
}

async fn accept(end: &End) -> io::Result<Stream> {
    match end {
        End::Listens(listener) => listener.accept().await,
        End::Connects(_) => std::future::pending().await,
    }
}

async fn open(helper: &Helper, name: &str) -> Result<Data> {
    let (session, block) = (&helper.session, &helper.block);
    Data::open(&helper.shared, session, block, name, BYTES_PROTOCOL).await
}

/// A name for the stream that nobody else can guess.
fn new_connection() -> Result<String> {
    let mut random = [0; 16];
    let filled = rustix::rand::getrandom(&mut random, rustix::rand::GetRandomFlags::empty());
    filled.map_err(|error| Error::Unable(format!("no random number: {error}")))?;
    let name = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(random);
    Ok(format!("conn:{name}"))
}

#[cfg(test)]
mod tests {
    use futures_util::SinkExt;
    use tokio::time::timeout;
    use tokio_tungstenite::tungstenite::Message;

    use super::*;
    use crate::socket::Socket;
    use crate::testing::{Parts, Place, connect, parts, read};

    async fn answer(server: &mut Socket, mut answer: Value) -> Value {
        let request = read(server).await;
        answer["type"] = "response".into();
        answer["id"] = request["id"].clone();
        let answer = Message::text(answer.to_string());
        server.send(answer).await.unwrap();
        request
    }

    #[tokio::test]
    async fn a_slow_answer_does_not_close_the_tunnel() {
        let (place, listener) = Place::new("tunnel");
        let Parts { shared, .. } = parts(&place);
        let mut server = connect(&shared, &listener).await;
        let route = Route::ToServer {
            listen: super::super::Listen::port(0),
            target: Target::port(1),
        };
        let (_open, closed) = watch::channel(());
        let session = SessionId::new("session:1");
        let starting = start(&shared, &session, route, closed);
        let made = json!({"payload": {"block_id": "block:1"}});
        let (state, _) = tokio::join!(starting, answer(&mut server, made));
        let mut state = state.unwrap();
        let error = |code: &str, status: u16| json!({"error": {"code": code, "status": status, "message": "no"}});
        for failed in [error("timeout", 504), error("conflict", 409)] {
            let request = answer(&mut server, failed).await;
            assert_eq!(request["method"], "session.own_block");
            assert_eq!(state.borrow().phase, TunnelPhase::Open);
        }
        answer(&mut server, json!({"payload": {}})).await;

        // The same link comes again. Now the block is not there.
        let link = shared.link().unwrap();
        shared.link.send_replace(Some(link));
        answer(&mut server, error("not_found", 404)).await;
        let closed = state.wait_for(|state| state.phase == TunnelPhase::Closed);
        let closed = timeout(Duration::from_secs(5), closed).await;
        assert!(closed.unwrap().is_ok());
    }
}
