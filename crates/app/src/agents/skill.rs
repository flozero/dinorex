//! The command `rex skill`, that adds Rex to the coding agents of this computer. It knows where
//! each agent keeps its files, and changes only what is Rex's in them.

use crate::command;
use rustix::net::sockopt::socket_peercred;
use serde::Deserialize;
use std::ffi::OsString;
use std::io::ErrorKind;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// The variables that put the files of an agent in another folder.
const FOLDERS: [&str; 2] = ["CLAUDE_CONFIG_DIR", "CODEX_HOME"];
const LIMIT: Duration = Duration::from_secs(10);
/// Not cut short without need: it writes files.
const LIMIT_OF_CHANGE: Duration = Duration::from_secs(30);

/// How to run the command.
#[derive(Clone, Debug, Default)]
pub struct Tool {
    /// Another home folder, in the tests.
    pub home: Option<PathBuf>,
    /// Those of [`FOLDERS`] that are not as in dinorex.
    folders: Vec<(&'static str, OsString)>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Agent {
    pub id: String,
    /// Whether it is on this computer.
    #[serde(default, rename = "detected")]
    pub is_here: bool,
    /// Whether it names the sessions. `None` when it is not set up.
    #[serde(default, rename = "session_naming")]
    pub names_sessions: Option<bool>,
    #[serde(default)]
    pub items: Vec<Item>,
}

/// A file of an agent with something of Rex in it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Item {
    #[serde(default)]
    pub path: Option<PathBuf>,
    pub state: ItemState,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemState {
    Current,
    Outdated,
    Missing,
    /// It has the same name, but Rex did not make it.
    Foreign,
    Unreadable,
    #[serde(other)]
    Unsupported,
}

impl ItemState {
    /// Whether something of Rex is there.
    pub fn is_there(self) -> bool {
        matches!(self, Self::Current | Self::Outdated)
    }
}

#[derive(Deserialize)]
struct Report {
    harnesses: Vec<Agent>,
}

#[derive(Deserialize)]
struct Done {
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Step {
    change: String,
    #[serde(default)]
    path: Option<PathBuf>,
    #[serde(default)]
    error: Option<String>,
}

/// What a click asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    SetUp,
    Remove,
    NameSessions(bool),
}

impl Tool {
    #[cfg(test)]
    pub fn of_home(home: PathBuf) -> Self {
        Self {
            home: Some(home),
            folders: Vec::new(),
        }
    }

    /// Takes the folders of the agents from the variables of the server that listens there: the
    /// agents run in its terminals. dinorex, started by the desktop, can have others.
    pub fn follow(&mut self, socket: &Path) {
        // No question to the server, which can be stuck.
        let server = UnixStream::connect(socket).ok();
        let server = server.and_then(|server| socket_peercred(server).ok());
        let variables = server.map(|server| {
            let pid = server.pid.as_raw_nonzero();
            std::fs::read(format!("/proc/{pid}/environ")).unwrap_or_default()
        });
        self.folders = folders(&variables.unwrap_or_default());
    }

    /// How each agent is now. It changes nothing.
    pub fn agents(&self) -> Result<Vec<Agent>, String> {
        let report: Report = self.run(&["status"], LIMIT)?;
        Ok(report.harnesses)
    }

    pub fn change(&self, change: Change, agents: &[String]) -> Result<(), String> {
        let mut args = vec![match change {
            Change::Remove => "remove",
            Change::SetUp | Change::NameSessions(_) => "setup",
        }];
        if let Change::NameSessions(on) = change {
            args.push(match on {
                true => "--session-naming=true",
                false => "--session-naming=false",
            });
        }
        for agent in agents {
            args.extend(["--agent", agent]);
        }
        let done: Done = self.run(&args, LIMIT_OF_CHANGE)?;
        done.steps.iter().find_map(problem).map_or(Ok(()), Err)
    }

    /// It fails with a sentence for the user. A command that did a part of the work has an answer
    /// too, and says there what is wrong.
    fn run<T: for<'a> Deserialize<'a>>(&self, args: &[&str], limit: Duration) -> Result<T, String> {
        let mut command = Command::new("rex");
        command
            .args(["--autostart=false", "skill"])
            .args(args)
            .arg("--json")
            .envs(self.folders.iter().cloned());
        if let Some(home) = &self.home {
            // The other variables could lead to the files of the user.
            let path = std::env::var_os("PATH").unwrap_or_default();
            command.env_clear().env("PATH", path).env("HOME", home);
        }
        let said = command::run(&mut command, limit).map_err(|error| match error.kind() {
            ErrorKind::NotFound => "The rex command is not installed.".to_owned(),
            ErrorKind::TimedOut => "The rex command does not answer.".to_owned(),
            _ => format!("The rex command does not start: {error}."),
        })?;
        serde_json::from_slice(&said.output).map_err(|_| {
            let message = String::from_utf8_lossy(&said.errors);
            let error = message
                .lines()
                .find_map(|line| line.strip_prefix("Error: "));
            match error {
                Some(error) => format!("The rex command says: {error}."),
                None => "This version of the rex command cannot set up agents.".to_owned(),
            }
        })
    }
}

/// What the variables of a process, as `/proc` has them, say of the folders of the agents.
fn folders(variables: &[u8]) -> Vec<(&'static str, OsString)> {
    let mut found = Vec::new();
    for variable in variables.split(|byte| *byte == 0) {
        for name in FOLDERS {
            let value = variable.strip_prefix(name.as_bytes());
            let value = value.and_then(|rest| rest.strip_prefix(b"="));
            if let Some(value) = value.filter(|value| !value.is_empty()) {
                found.push((name, OsString::from_vec(value.to_vec())));
            }
        }
    }
    found
}

/// What went wrong with a file, if something did.
fn problem(step: &Step) -> Option<String> {
    let path = step.path.as_deref().unwrap_or(Path::new("a file"));
    let path = path.display();
    match (step.change.as_str(), &step.error) {
        ("conflict", _) => Some(format!(
            "{path} is another skill with the same name. It stays as it is: move it away, then set up again."
        )),
        (_, Some(error)) => Some(format!("{path} stays as it is: {error}")),
        ("failed", None) => Some(format!("{path} could not be changed.")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_is_read() {
        let text = r#"{"scope": "user", "harnesses": [
            {"id": "claude", "detected": true, "session_naming": false, "items": [
                {"kind": "skill", "path": "/h/skills/rex", "state": "current"},
                {"kind": "hook", "path": "/h/settings.json", "state": "unreadable", "error": "bad"}
            ]},
            {"id": "new", "items": [{"kind": "hook", "state": "something new"}]}
        ]}"#;
        let report: Report = serde_json::from_str(text).unwrap();
        let [claude, new] = &report.harnesses[..] else {
            panic!("two agents");
        };
        assert!(claude.is_here && !new.is_here);
        assert_eq!(claude.names_sessions, Some(false));
        assert_eq!(claude.items[1].state, ItemState::Unreadable);
        assert_eq!(new.items[0].state, ItemState::Unsupported);
    }

    #[test]
    fn the_folders_of_the_server_are_found() {
        let variables = b"HOME=/h\0CODEX_HOME=/a b\0CODEX_HOMES=/no\0CLAUDE_CONFIG_DIR=\0";
        assert_eq!(folders(variables), [("CODEX_HOME", "/a b".into())]);
        assert!(folders(b"").is_empty());
    }

    #[test]
    fn a_file_that_stays_is_told() {
        let step = |text: &str| problem(&serde_json::from_str(text).unwrap());
        assert_eq!(step(r#"{"change": "created", "path": "/a"}"#), None);
        assert_eq!(step(r#"{"change": "skipped", "reason": "no hooks"}"#), None);
        let conflict = step(r#"{"change": "conflict", "path": "/a"}"#).unwrap();
        assert!(conflict.starts_with("/a is another skill"), "{conflict}");
        let failed = step(r#"{"change": "failed", "path": "/a", "error": "line 1"}"#).unwrap();
        assert!(failed.contains("line 1"), "{failed}");
    }
}
