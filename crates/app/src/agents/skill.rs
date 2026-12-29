//! The command `rex skill`, that adds Rex to the coding agents of this computer. It knows where
//! each agent keeps its files, and changes only what is Rex's in them.

use serde::Deserialize;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// How to run the command. The home folder is another one in the tests.
#[derive(Clone, Debug, Default)]
pub struct Tool {
    pub home: Option<PathBuf>,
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
    /// How each agent is now. It changes nothing.
    pub fn agents(&self) -> Result<Vec<Agent>, String> {
        let report: Report = self.run(&["status"])?;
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
        let done: Done = self.run(&args)?;
        done.steps.iter().find_map(problem).map_or(Ok(()), Err)
    }

    /// It fails with a sentence for the user. A command that did a part of the work has an answer
    /// too, and says there what is wrong.
    fn run<T: for<'a> Deserialize<'a>>(&self, args: &[&str]) -> Result<T, String> {
        let mut command = Command::new("rex");
        command
            .args(["--autostart=false", "skill"])
            .args(args)
            .arg("--json")
            .stdin(Stdio::null());
        if let Some(home) = &self.home {
            // The other variables could lead to the files of the user.
            let path = std::env::var_os("PATH").unwrap_or_default();
            command.env_clear().env("PATH", path).env("HOME", home);
        }
        let output = command.output().map_err(|error| match error.kind() {
            ErrorKind::NotFound => "The rex command is not installed.".to_owned(),
            _ => format!("The rex command does not start: {error}."),
        })?;
        serde_json::from_slice(&output.stdout).map_err(|_| {
            let message = String::from_utf8_lossy(&output.stderr);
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
