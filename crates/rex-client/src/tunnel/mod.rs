//! Tunnels: programs on one side reach a port or a Unix socket on the other side.
//!
//! The server has one end, a block without a window, and this client has the other. When the
//! connection to the server is lost, what goes through the tunnel ends, and the tunnel comes back
//! with the connection.

mod local;
mod relay;
mod run;

use std::fmt;
use std::path::PathBuf;

use serde_json::json;
use tokio::sync::watch;

use crate::ids::*;
use crate::rex::{Reply, Rex};
use crate::{Error, Result};

/// Where a tunnel starts and ends.
#[derive(Clone, Debug, PartialEq)]
pub enum Route {
    /// Programs of this computer reach something that the server can reach, as `ssh -L`.
    ToServer { listen: Listen, target: Target },
    /// Programs of the server reach something that this computer can reach, as `ssh -R`.
    FromServer { listen: Listen, target: Target },
    /// The terminals of the session use the SSH agent of this computer. The path is the one of
    /// `SSH_AUTH_SOCK`. Anyone who acts as the account of the server can use its keys meanwhile.
    SshAgent(PathBuf),
}

/// Where the tunnel waits for programs.
#[derive(Clone, Debug, PartialEq)]
pub enum Listen {
    Port {
        /// 0 takes a free one.
        port: u16,
        /// Lets other computers connect too. Only when the user asks for it.
        everyone: bool,
    },
    /// A socket that only this user can open. On the server, a path that is whole or starts with
    /// `~/`.
    Socket(PathBuf),
}

/// What the tunnel connects to. It does not have to be there yet.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Port { host: String, port: u16 },
    Socket(PathBuf),
}

impl Listen {
    /// A port that only programs of the same computer can reach.
    pub fn port(port: u16) -> Self {
        Listen::Port {
            port,
            everyone: false,
        }
    }

    fn address(everyone: bool) -> &'static str {
        if everyone { "0.0.0.0" } else { "127.0.0.1" }
    }
}

impl Target {
    /// A port of the computer where the tunnel comes out.
    pub fn port(port: u16) -> Self {
        Target::Port {
            host: "localhost".into(),
            port,
        }
    }
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Target::Port { host, port } if host.contains(':') => write!(f, "[{host}]:{port}"),
            Target::Port { host, port } => write!(f, "{host}:{port}"),
            Target::Socket(path) => write!(f, "{}", path.display()),
        }
    }
}

/// How a tunnel is.
#[derive(Clone, Debug, PartialEq)]
pub struct TunnelState {
    /// Where it listens: an address with its port, or the path of a socket. A free port that the
    /// server took changes when the server starts again.
    pub address: String,
    pub connections: usize,
    /// Why the last connection that failed did. The tunnel goes on.
    pub last_error: Option<Error>,
    pub phase: TunnelPhase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TunnelPhase {
    Open,
    /// The server is not there. The tunnel comes back with it.
    Waiting,
    /// It was closed, here or by someone else. It does not come back.
    Closed,
}

/// An open tunnel. Dropping it closes it, and cuts its connections.
pub struct Tunnel {
    state: watch::Receiver<TunnelState>,
    /// The tunnel ends when this goes away.
    _open: watch::Sender<()>,
}

impl Tunnel {
    pub fn state(&self) -> TunnelState {
        self.state.borrow().clone()
    }

    /// Follows the state on its own, for example to draw it. It does not keep the tunnel open.
    pub fn follow(&self) -> TunnelFollower {
        TunnelFollower(self.state.clone())
    }
}

pub struct TunnelFollower(watch::Receiver<TunnelState>);

impl TunnelFollower {
    /// Waits for the next change. `None` when the tunnel is closed and that was told.
    pub async fn changed(&mut self) -> Option<TunnelState> {
        self.0.changed().await.ok()?;
        Some(self.0.borrow_and_update().clone())
    }
}

impl Rex {
    /// Opens a tunnel. The answer comes once it listens.
    pub fn open_tunnel(&self, session: &SessionId, route: Route) -> Reply<Tunnel> {
        let (shared, session) = (self.shared.clone(), session.clone());
        self.spawn(async move {
            let (open, closed) = watch::channel(());
            let state = run::start(&shared, &session, route, closed).await?;
            Ok(Tunnel { state, _open: open })
        })
    }
}

/// The options of the block that connects to a target on the server.
fn dial_options(target: &Target, address: &str) -> Result<serde_json::Value> {
    Ok(match target {
        Target::Port { host, port } => {
            json!({"host": host, "port": port, "client_address": address})
        }
        Target::Socket(path) => json!({"path": text(path)?, "client_address": address}),
    })
}

/// The options of the block that listens on the server.
fn listen_options(listen: &Listen, target: &str) -> Result<serde_json::Value> {
    Ok(match listen {
        Listen::Port { port, everyone } => {
            let address = Listen::address(*everyone);
            json!({"address": address, "port": port, "client_target": target})
        }
        Listen::Socket(path) => json!({"path": text(path)?, "client_target": target}),
    })
}

/// What the server shows of the end that is here. A far one does not learn a path of this computer.
fn told(end: String, same_computer: bool) -> String {
    match end.starts_with('/') && !same_computer {
        true => "a socket".into(),
        false => end,
    }
}

fn text(path: &std::path::Path) -> Result<&str> {
    let text = path.to_str();
    text.ok_or(Error::Unable("this path is not valid text".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_this_computer_connects_by_default() {
        let options = listen_options(&Listen::port(80), "localhost:3000").unwrap();
        assert_eq!(options["address"], "127.0.0.1");
        assert_eq!(options["client_target"], "localhost:3000");
        let everyone = Listen::Port {
            port: 80,
            everyone: true,
        };
        let options = listen_options(&everyone, "localhost:3000").unwrap();
        assert_eq!(options["address"], "0.0.0.0");
    }

    #[test]
    fn a_far_server_does_not_learn_paths() {
        let path = "/home/me/agent.sock".to_owned();
        assert_eq!(told(path.clone(), true), path);
        assert_eq!(told(path, false), "a socket");
        assert_eq!(told("localhost:80".into(), false), "localhost:80");
    }

    #[test]
    fn an_address_of_version_6_has_brackets() {
        let target = Target::Port {
            host: "::1".into(),
            port: 80,
        };
        assert_eq!(target.to_string(), "[::1]:80");
    }
}
