//! How a host is doing, as the user sees it.

use super::Doubt;
use crate::core::Core;
use crate::failure::sentence;
use rex_client::{ConnectionState, Error, Question, State};

#[derive(Clone, Debug, PartialEq)]
pub enum HostStatus {
    /// The user has disconnected it.
    Disconnected,
    /// Another host of the list leads to the same server, and is the one that is connected.
    SameAs(String),
    Connecting,
    /// `ssh` asks something.
    Asks(Question),
    /// The server is not the one that the user knows.
    Doubt(Doubt),
    /// The other side waits for something that the user does elsewhere. This is what it printed.
    Waits(String),
    Connected,
    /// It is tried again and again.
    Offline(Error),
    /// Only the user can do something about it.
    Failed(Error),
}

impl HostStatus {
    pub fn of(core: &Core) -> Self {
        match read(core.state()) {
            // A cut that nobody would notice.
            Self::Offline(_) if !core.is_down() && !core.state().sessions.is_empty() => {
                Self::Connected
            }
            status => status,
        }
    }

    pub fn is_connected(&self) -> bool {
        match self {
            Self::Doubt(doubt) => doubt.is_connected,
            status => *status == Self::Connected,
        }
    }

    /// Whether the user has something to do.
    pub fn needs_user(&self) -> bool {
        matches!(
            self,
            Self::Asks(_) | Self::Doubt(_) | Self::Waits(_) | Self::Failed(_)
        )
    }

    /// Whether the user can ask for another attempt.
    pub fn can_retry(&self) -> bool {
        match self {
            // The user must change its address.
            Self::Failed(Error::Unable(_)) => false,
            status => matches!(status, Self::Offline(_) | Self::Failed(_)),
        }
    }

    /// Short, for the line under a name.
    pub fn text(&self) -> String {
        match self {
            Self::Disconnected => "Disconnected".into(),
            Self::SameAs(name) => format!("Same server as {name}"),
            Self::Connecting => "Connecting…".into(),
            Self::Asks(_) => "Waiting for your answer".into(),
            Self::Doubt(Doubt {
                twin: Some(twin), ..
            }) => format!("The same server as {twin}?"),
            Self::Doubt(Doubt {
                named_by: Some(other),
                ..
            }) => format!("Has it terminals of {other}?"),
            Self::Doubt(_) => "Another server answers".into(),
            Self::Waits(_) => "Waiting for you".into(),
            Self::Connected => "Connected".into(),
            Self::Offline(error) | Self::Failed(error) => trouble(error),
        }
    }

    /// All that is known of what went wrong, to read or to copy.
    pub fn details(&self) -> Option<String> {
        match self {
            Self::Offline(error) | Self::Failed(error) => {
                let said = error.said().filter(|said| !said.is_empty());
                Some(said.map_or_else(|| trouble(error), str::to_owned))
            }
            Self::Waits(said) => Some(said.clone()),
            _ => None,
        }
    }
}

fn read(state: &State) -> HostStatus {
    if let ConnectionState::Connected = state.connection {
        return HostStatus::Connected;
    }
    if let Some(question) = &state.way.question {
        return HostStatus::Asks(question.clone());
    }
    if !state.way.said.is_empty() {
        return HostStatus::Waits(state.way.said.trim().to_owned());
    }
    match &state.connection {
        ConnectionState::Reconnecting { error, .. } => HostStatus::Offline(error.clone()),
        ConnectionState::Failed(error) => HostStatus::Failed(error.clone()),
        _ => HostStatus::Connecting,
    }
}

/// One sentence, without what `ssh` printed.
fn trouble(error: &Error) -> String {
    let text = match error {
        // The words of the client are about this computer.
        Error::ServerNotRunning => "Nothing answers",
        Error::NoRex => "Rex is not installed there",
        Error::NoAutostart => "Rex is not running there",
        Error::Denied { said } if said.contains("Host key verification failed") => {
            "Its key is not the known one"
        }
        Error::Denied { .. } => "It did not let you in",
        Error::NotSignedIn { .. } => "You did not sign in",
        Error::Program {
            program: "ssh",
            said,
        } => return last_words(said, "ssh cannot connect"),
        Error::Program { said, .. } => return last_words(said, "rex cannot connect"),
        Error::HttpStatus(status) => return format!("It answered with HTTP status {status}."),
        error => return sentence(error),
    };
    format!("{text}.")
}

/// The last line says the most, such as "connect to host studio port 22: Connection refused".
fn last_words(said: &str, else_say: &str) -> String {
    let last = said.lines().rfind(|line| !line.trim().is_empty());
    let last = last.map(|line| line.trim().trim_start_matches("ssh: "));
    sentence(last.unwrap_or(else_say))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rex_client::{QuestionKind, WayState};

    fn state(connection: ConnectionState, said: &str, question: Option<Question>) -> State {
        State {
            connection,
            way: WayState {
                said: said.into(),
                question,
            },
            ..State::default()
        }
    }

    #[test]
    fn a_question_comes_before_the_rest() {
        let question = Question {
            id: 1,
            text: "Password:".into(),
            kind: QuestionKind::Secret,
            again: false,
        };
        let connecting = ConnectionState::Connecting;
        let asks = state(connecting.clone(), "hello", Some(question.clone()));
        assert_eq!(read(&asks), HostStatus::Asks(question));
        let waits = state(connecting.clone(), "visit https://a.example\n", None);
        assert_eq!(read(&waits).details().unwrap(), "visit https://a.example");
        assert!(read(&waits).needs_user());
        assert_eq!(read(&state(connecting, "", None)), HostStatus::Connecting);
    }

    #[test]
    fn the_error_of_ssh_is_short_and_whole() {
        let said = "Welcome\nssh: connect to host box port 22: Connection refused\n";
        let status = HostStatus::Offline(Error::Program {
            program: "ssh",
            said: said.into(),
        });
        assert_eq!(
            status.text(),
            "Connect to host box port 22: Connection refused."
        );
        assert_eq!(status.details().unwrap(), said);
        assert!(status.can_retry() && !status.needs_user());
    }
}
