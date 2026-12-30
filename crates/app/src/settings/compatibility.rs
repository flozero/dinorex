//! Whether dinorex and the server understand each other, in words.

use crate::command;
#[cfg(not(test))]
use gpui::AppContext;
use gpui::{App, Task};
use serde::Deserialize;
use std::process::Command;
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(10);

/// What a Rex says of itself. An older one can leave some of it out.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Version {
    #[serde(alias = "rex_version")]
    pub version: Option<String>,
    /// As RFC 3339, in the time of Greenwich.
    built_at: Option<String>,
}

impl Version {
    /// The one of the `rex` command of this computer: a server that starts now would have it.
    pub fn installed() -> Option<Self> {
        let mut command = Command::new("rex");
        command.args(["--autostart=false", "version", "--json"]);
        let said = command::run(&mut command, LIMIT).ok()?;
        serde_json::from_slice(&said.output).ok()
    }

    /// The same, asked in the background.
    #[cfg(not(test))]
    pub fn of_the_command(cx: &App) -> Task<Option<Self>> {
        cx.background_spawn(async { Self::installed() })
    }

    /// The tests say which one is installed: they have only one `rex`.
    #[cfg(test)]
    pub fn of_the_command(cx: &App) -> Task<Option<Self>> {
        Task::ready(cx.try_global::<Self>().cloned())
    }

    #[cfg(test)]
    pub fn built_at(time: &str) -> Self {
        Self {
            version: None,
            built_at: Some(time.to_owned()),
        }
    }

    pub fn is_newer_than(&self, other: &Self) -> bool {
        // Two times written the same way are in the order of their letters.
        let both = self.built_at.as_ref().zip(other.built_at.as_ref());
        both.is_some_and(|(ours, theirs)| ours > theirs)
    }
}

/// `ours` and `theirs`: the revisions of the API.
pub fn words(ours: u32, theirs: u32, running: &Version, installed: Option<&Version>) -> String {
    let newer = installed.filter(|installed| installed.is_newer_than(running));
    if let Some(version) = newer.and_then(|installed| installed.version.as_deref()) {
        return format!("Rex {version} is installed. The server uses it once it restarts.");
    }
    match ours.cmp(&theirs) {
        std::cmp::Ordering::Equal => "The server and dinorex know the same features.",
        std::cmp::Ordering::Greater => {
            "The server is older than dinorex. All it can do works, without the newest features."
        }
        std::cmp::Ordering::Less => {
            "The server is newer than dinorex. All of dinorex works, and an update of it would \
             bring more."
        }
    }
    .to_owned()
}

#[cfg(test)]
impl gpui::Global for Version {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_case_has_its_words() {
        let version = |version: &str, built_at: &str| Version {
            version: Some(version.to_owned()),
            built_at: Some(built_at.to_owned()),
        };
        let old = version("1.0.0", "2026-12-03T00:00:00Z");
        let new = version("1.1.0", "2026-12-23T22:37:54Z");
        assert!(words(69, 69, &new, Some(&new)).contains("same features"));
        assert!(words(69, 69, &old, Some(&new)).starts_with("Rex 1.1.0 is installed"));
        // The one that runs was built from its sources.
        assert!(words(69, 69, &new, Some(&old)).contains("same features"));
        assert!(words(69, 60, &new, None).contains("older than dinorex"));
        assert!(words(69, 70, &new, None).contains("newer than dinorex"));
    }
}
