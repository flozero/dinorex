//! Opens the connections to the server, whatever way leads there.
//!
//! The control connection finds the way, and the other connections take the same one.

mod folder;
mod lines;
mod plugin;
mod ssh;
mod tls;
mod web;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::UnixStream;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

pub use ssh::ask::answer_ssh;
pub(crate) use web::Site;

use crate::address::Address;
use crate::hello::CONTROL_PROTOCOL;
use crate::shared::{Shared, lock};
use crate::socket::{self, Socket};
use crate::{Error, Result};

/// Bytes in both directions.
pub(crate) trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

/// The programs that lead to other computers. They are the user's own, with their settings.
#[derive(Clone, Debug)]
pub struct Programs {
    pub ssh: PathBuf,
    pub rex: PathBuf,
    /// What `ssh` runs to ask the user something. It must call [`answer_ssh`] first.
    pub asker: PathBuf,
    /// The socket of the SSH agent to use. `None`: `ssh` decides.
    pub ssh_agent: Option<PathBuf>,
}

impl Default for Programs {
    fn default() -> Self {
        Programs {
            ssh: "ssh".into(),
            rex: "rex".into(),
            // Still good when an update replaced the file of this program.
            asker: format!("/proc/{}/exe", std::process::id()).into(),
            ssh_agent: None,
        }
    }
}

/// How one connection reaches the server.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Way {
    Socket(PathBuf),
    Web(Site),
}

impl Way {
    pub async fn connect(&self) -> Result<Box<dyn Stream>> {
        match self {
            Way::Socket(path) => Ok(Box::new(connect_socket(path).await?)),
            Way::Web(site) => site.connect().await,
        }
    }
}

async fn connect_socket(path: &Path) -> Result<UnixStream> {
    let stream = UnixStream::connect(path).await?;
    if stream.peer_cred()?.uid() != rustix::process::getuid().as_raw() {
        return Err(Error::WrongUser);
    }
    Ok(stream)
}

pub(crate) struct Dialer {
    road: Road,
    /// The way of the last control connection.
    way: Mutex<Option<Way>>,
}

enum Road {
    Straight(PathBuf),
    Web(web::Finder),
    Ssh(Box<ssh::Ssh>),
    Plugin(Box<plugin::Plugin>),
}

impl Dialer {
    pub fn new(address: Address, programs: Programs) -> Self {
        let road = match address {
            Address::Socket(path) => Road::Straight(path),
            Address::Web(address) => Road::Web(web::Finder::new(address)),
            Address::Ssh(address) => Road::Ssh(Box::new(ssh::Ssh::new(address, programs))),
            Address::Plugin(address) => {
                Road::Plugin(Box::new(plugin::Plugin::new(address, programs)))
            }
        };
        Dialer {
            road,
            way: Mutex::default(),
        }
    }

    /// Opens a control connection. `shared` hears what the user has to know or to answer.
    pub async fn open_control(&self, shared: &Arc<Shared>) -> Result<Socket> {
        let (socket, way) = match &self.road {
            Road::Straight(path) => open(Way::Socket(path.clone())).await?,
            Road::Web(finder) => finder.open().await?,
            Road::Ssh(ssh) => {
                let opened = open(Way::Socket(ssh.socket(shared).await?)).await;
                if opened.is_err() {
                    ssh.hang_up().await;
                }
                opened?
            }
            Road::Plugin(plugin) => {
                let opened = open(Way::Socket(plugin.socket(shared).await?)).await;
                if opened.is_err() {
                    plugin.hang_up().await;
                }
                opened?
            }
        };
        *lock(&self.way) = Some(way);
        Ok(socket)
    }

    /// Opens a data connection, the way the control connection goes.
    pub async fn open_data(
        &self,
        subprotocol: &'static str,
        limits: WebSocketConfig,
    ) -> Result<Socket> {
        let way = self.way().ok_or(Error::NotConnected)?;
        socket::open(&way, "/api/data", subprotocol, limits).await
    }

    pub fn way(&self) -> Option<Way> {
        lock(&self.way).clone()
    }

    pub fn is_plain_http(&self) -> bool {
        matches!(&*lock(&self.way), Some(Way::Web(site)) if !site.secure)
    }

    /// Stops what the way needs, such as `ssh`.
    pub async fn hang_up(&self) {
        match &self.road {
            Road::Ssh(ssh) => ssh.hang_up().await,
            Road::Plugin(plugin) => plugin.hang_up().await,
            Road::Straight(_) | Road::Web(_) => {}
        }
    }
}

async fn open(way: Way) -> Result<(Socket, Way)> {
    let socket = socket::open(&way, "/api/control", CONTROL_PROTOCOL, Default::default()).await?;
    Ok((socket, way))
}
