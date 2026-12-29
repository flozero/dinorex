//! The sockets of this computer: the one that listens, and the ones that connect to a target.

use std::fs::{DirBuilder, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, PermissionsExt};
use std::os::unix::net;
use std::path::{Path, PathBuf};

use tokio::net::{TcpListener, TcpStream, UnixListener, UnixStream};
use tokio::task::spawn_blocking;

use super::{Listen, Target};
use crate::{Error, Result};

pub(super) enum Stream {
    Tcp(TcpStream),
    Unix(UnixStream),
}

pub(super) enum Listener {
    Tcp(TcpListener),
    Unix(UnixListener, SocketFile),
}

/// The socket goes away with its listener.
pub(super) struct SocketFile(PathBuf);

impl Drop for SocketFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

impl Listener {
    pub async fn open(listen: &Listen) -> Result<Listener> {
        match listen {
            Listen::Port { port, everyone } => {
                let listener = TcpListener::bind((Listen::address(*everyone), *port)).await;
                let why = |error| Error::Unable(format!("cannot use the port {port}: {error}"));
                Ok(Listener::Tcp(listener.map_err(|error| why(said(&error)))?))
            }
            Listen::Socket(path) => {
                let path = path.clone();
                let binding = spawn_blocking(move || {
                    let listener = bind(&path).map_err(|error| Error::file(&path, &error))?;
                    Ok::<_, Error>((listener, SocketFile(path)))
                });
                let (listener, file) = binding.await.map_err(|_| Error::Closed)??;
                Ok(Listener::Unix(UnixListener::from_std(listener)?, file))
            }
        }
    }

    pub fn address(&self) -> Result<String> {
        match self {
            Listener::Tcp(listener) => Ok(listener.local_addr()?.to_string()),
            Listener::Unix(_, path) => Ok(path.0.display().to_string()),
        }
    }

    pub async fn accept(&self) -> io::Result<Stream> {
        match self {
            Listener::Tcp(listener) => {
                let (stream, _) = listener.accept().await?;
                stream.set_nodelay(true)?;
                Ok(Stream::Tcp(stream))
            }
            Listener::Unix(listener, _) => Ok(Stream::Unix(listener.accept().await?.0)),
        }
    }
}

/// Takes the place of a socket that a killed program left, and of nothing else.
fn bind(path: &Path) -> io::Result<net::UnixListener> {
    if let Some(parent) = path.parent() {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)?;
    }
    let is_socket = std::fs::symlink_metadata(path).is_ok_and(|file| file.file_type().is_socket());
    if is_socket {
        let answer = net::UnixStream::connect(path);
        if answer.is_err_and(|error| error.kind() == io::ErrorKind::ConnectionRefused) {
            std::fs::remove_file(path)?;
        }
    }
    let listener = net::UnixListener::bind(path)?;
    listener.set_nonblocking(true)?;
    std::fs::set_permissions(path, Permissions::from_mode(0o600))?;
    Ok(listener)
}

pub(super) async fn connect(target: &Target) -> Result<Stream> {
    let connected = match target {
        Target::Port { host, port } => {
            let connected = TcpStream::connect((host.as_str(), *port)).await;
            connected.and_then(|stream| {
                stream.set_nodelay(true)?;
                Ok(Stream::Tcp(stream))
            })
        }
        Target::Socket(path) => UnixStream::connect(path).await.map(Stream::Unix),
    };
    connected.map_err(|error| {
        let why = said(&error);
        Error::Unable(format!("cannot connect to {target}: {why}"))
    })
}

fn said(error: &io::Error) -> String {
    match error.raw_os_error() {
        Some(_) => error.kind().to_string(),
        // Such as a name that no server knows.
        None => error.to_string(),
    }
}
