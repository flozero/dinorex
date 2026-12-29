use std::path::{Path, PathBuf};

/// What can go wrong. No text here holds a ticket, a token or typed text.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("the Rex server is not running")]
    ServerNotRunning,
    #[error("cannot reach the Rex server: {0}")]
    Unreachable(String),
    #[error("the server answered with HTTP status {0}")]
    HttpStatus(u16),
    #[error("nothing at this address speaks HTTPS")]
    NotSecure,
    #[error("the certificate of the server is not good: {0}")]
    Certificate(String),
    /// What `ssh`, or the `rex` command, said before it stopped. Show it, do not log it.
    #[error("{program} could not connect")]
    Program { program: &'static str, said: String },
    /// `ssh` did not let the user in: a wrong password, or an unknown host. Another attempt needs
    /// the user.
    #[error("ssh did not let you in")]
    Denied { said: String },
    /// `ssh`, or the `rex` command, showed a link to sign in, and the user did not. Another attempt
    /// would open another page: it waits for them.
    #[error("you did not sign in")]
    NotSignedIn { said: String },
    /// Not the server that the app expects. Nothing was sent to it, and nothing is before
    /// [`crate::Rex::expect`] says that it is the right one.
    #[error("another server answers at this address")]
    OtherServer { host_id: String },
    #[error("Rex is not installed on the other computer")]
    NoRex,
    #[error("Rex is not running on the other computer, and must not be started")]
    NoAutostart,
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

    /// What another program said, for people.
    pub fn said(&self) -> Option<&str> {
        match self {
            Error::Program { said, .. } | Error::Denied { said } | Error::NotSignedIn { said } => {
                Some(said)
            }
            _ => None,
        }
    }

    /// True when another attempt can only work after the user did something.
    pub fn needs_user(&self) -> bool {
        matches!(
            self,
            Error::Incompatible(_)
                | Error::WrongUser
                | Error::Certificate(_)
                | Error::HttpStatus(401 | 403)
                | Error::Denied { .. }
                | Error::NotSignedIn { .. }
                | Error::OtherServer { .. }
                | Error::NoRex
                | Error::NoAutostart
        )
    }

    /// True when trying again after a reconnect can work.
    pub fn is_connection(&self) -> bool {
        matches!(
            self,
            Error::ServerNotRunning
                | Error::Unreachable(_)
                | Error::HttpStatus(_)
                | Error::NotSecure
                | Error::Certificate(_)
                | Error::Program { .. }
                | Error::Denied { .. }
                | Error::NotSignedIn { .. }
                | Error::NoRex
                | Error::NoAutostart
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
