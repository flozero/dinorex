use std::path::{Path, PathBuf};

/// What can go wrong. No text here holds a ticket, a token or typed text.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("the Rex server is not running")]
    ServerNotRunning,
    #[error("cannot reach the Rex server: {0}")]
    Unreachable(String),
    #[error("the Rex socket belongs to another user")]
    WrongUser,
    #[error("the Rex server refused the connection ({0})")]
    HelloRefused(String),
    #[error("this Rex server and this app have no API revision in common ({0})")]
    Incompatible(String),
    #[error("not connected to the Rex server")]
    NotConnected,
    #[error("the connection to the Rex server was lost")]
    ConnectionLost,
    #[error("{method}: no answer in time")]
    Timeout { method: String },
    /// `message` is the server's text for people. It can quote the request: show it, do not log it.
    #[error("{method} failed: {code}")]
    Server {
        method: String,
        code: String,
        status: u16,
        message: String,
    },
    #[error("{method}: the request is too large for the server")]
    TooLarge { method: String },
    #[error("{method}: the server sent an answer this app cannot read")]
    BadAnswer { method: String },
    #[error("no such {0}")]
    Unknown(&'static str),
    #[error("the terminal stream failed: {0}")]
    Stream(String),
    /// Text for people: why the server ended a copy, a tunnel or a sound.
    #[error("the server stopped it: {0}")]
    Stopped(String),
    /// A file of this computer.
    #[error("{}: {reason}", path.display())]
    File { path: PathBuf, reason: String },
    /// Something this computer cannot do, in words for people.
    #[error("{0}")]
    Unable(String),
    #[error("cancelled")]
    Cancelled,
    #[error("the client was closed")]
    Closed,
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

impl Error {
    pub(crate) fn file(path: &Path, error: &std::io::Error) -> Self {
        Error::File {
            path: path.to_owned(),
            reason: error.kind().to_string(),
        }
    }

    /// The server's error code, such as `not_found`.
    pub fn code(&self) -> Option<&str> {
        match self {
            Error::Server { code, .. } => Some(code),
            _ => None,
        }
    }

    /// True when the server is too old for the call.
    pub fn is_unsupported(&self) -> bool {
        matches!(self.code(), Some("method_not_found" | "revision_too_low"))
    }

    /// True when trying again after a reconnect can work.
    pub fn is_connection(&self) -> bool {
        matches!(
            self,
            Error::ServerNotRunning
                | Error::Unreachable(_)
                | Error::NotConnected
                | Error::ConnectionLost
        )
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        use std::io::ErrorKind::{ConnectionRefused, NotFound};
        match error.kind() {
            NotFound | ConnectionRefused => Error::ServerNotRunning,
            kind => Error::Unreachable(kind.to_string()),
        }
    }
}
