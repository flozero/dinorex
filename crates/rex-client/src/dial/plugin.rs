//! Addresses of the network plugins of Rex. Only the `rex` command knows them, so it stays open
//! and carries a socket of a private folder to the server.

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use tokio::io::AsyncReadExt;
use tokio::process::{Child, ChildStderr, ChildStdout, Command};
use tokio::sync::Mutex;
use tokio::time::{Instant, sleep, timeout};

use super::Programs;
use super::folder::PrivateFolder;
use super::lines::Lines;
use super::ssh::{clean, has_link, script::socket, tell};
use crate::address::PluginAddress;
use crate::shared::Shared;
use crate::{Error, Result};

/// The user may have to sign in with the link that the plugin prints.
const PATIENCE: &str = "5m";
/// All that one command can take: more than the time it gives itself.
const LONGEST_WAIT: Duration = Duration::from_secs(6 * 60);
/// What a command answers, and what it says meanwhile.
const LONGEST_ANSWER: u64 = 4 * 1024 * 1024;
const LONGEST_SAID: usize = 8 * 1024;
/// How long the relay takes to open its socket.
const OPENING: Duration = Duration::from_secs(20);

pub(super) struct Plugin {
    address: PluginAddress,
    programs: Programs,
    running: Mutex<Option<Relay>>,
}

struct Relay {
    process: Child,
    socket: PathBuf,
    _folder: PrivateFolder,
}

impl Plugin {
    pub fn new(address: PluginAddress, programs: Programs) -> Self {
        Plugin {
            address,
            programs,
            running: Mutex::default(),
        }
    }

    pub async fn socket(&self, shared: &Arc<Shared>) -> Result<PathBuf> {
        let mut slot = self.running.lock().await;
        if let Some(relay) = slot.as_mut()
            && relay.process.try_wait()?.is_none()
        {
            return Ok(relay.socket.clone());
        }
        *slot = None;
        let started = self.start(shared).await;
        shared.edit_way(|way| *way = Default::default());
        Ok(slot.insert(started?).socket.clone())
    }

    pub async fn hang_up(&self) {
        self.running.lock().await.take();
    }

    async fn start(&self, shared: &Arc<Shared>) -> Result<Relay> {
        let there = self.find(shared).await?;
        let session = self.session(shared).await?;
        let folder = PrivateFolder::new()?;
        let socket = folder.path().join("rex");
        let mut command = self.command();
        command
            .args(["forward", "new"])
            .arg(format!("--session={session}"))
            .arg("-L")
            .arg(format!("{}:{there}", socket.display()))
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut process = command
            .spawn()
            .map_err(|error| failure(error.to_string()))?;
        let end = Instant::now() + OPENING;
        while !socket.exists() {
            if process.try_wait()?.is_some() || Instant::now() > end {
                return Err(failure(String::new()));
            }
            sleep(Duration::from_millis(20)).await;
        }
        Ok(Relay {
            process,
            socket,
            _folder: folder,
        })
    }

    /// The socket of the server, on its computer.
    async fn find(&self, shared: &Arc<Shared>) -> Result<String> {
        let args = ["--timeout", PATIENCE, "server", "status", "--json"];
        socket(&self.output(&args, shared).await?).ok_or(Error::Unreachable(
            "this server has no socket to use".into(),
        ))
    }

    /// The relay belongs to a session, and shows nothing in it. Any one will do.
    async fn session(&self, shared: &Arc<Shared>) -> Result<String> {
        #[derive(Deserialize)]
        struct List {
            sessions: Vec<Listed>,
        }
        #[derive(Deserialize)]
        struct Listed {
            session_id: String,
        }
        let list = self.output(&["session", "ls", "--json"], shared).await?;
        let list = serde_json::from_str::<List>(&list);
        let sessions = list.map(|list| list.sessions).unwrap_or_default();
        match sessions.into_iter().next() {
            Some(session) => Ok(session.session_id),
            None => {
                let made = self.output(&["session", "new"], shared).await?;
                Ok(made.trim().to_owned())
            }
        }
    }

    /// Runs the command to its end, and shows the user what it says meanwhile.
    async fn output(&self, args: &[&str], shared: &Shared) -> Result<String> {
        let mut command = self.command();
        command
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut process = command
            .spawn()
            .map_err(|error| failure(error.to_string()))?;
        let errors = process.stderr.take().ok_or(Error::Closed)?;
        let output = process.stdout.take().ok_or(Error::Closed)?;
        let all = async { tokio::join!(listen(errors, shared), read(output), process.wait()) };
        let all = timeout(LONGEST_WAIT, all).await;
        let Ok((said, answer, status)) = all else {
            let said = shared.model().state().way.said.clone();
            return Err(match has_link(&said) {
                true => Error::NotSignedIn { said },
                false => Error::Unreachable("no answer in time".into()),
            });
        };
        match status?.success() {
            true => Ok(answer?),
            false if has_link(&said) => Err(Error::NotSignedIn { said }),
            false => Err(failure(said)),
        }
    }

    fn command(&self) -> Command {
        let mut command = Command::new(&self.programs.rex);
        command
            .arg("-S")
            .arg(self.address.as_str())
            .arg("--autostart=false")
            .stdin(Stdio::null())
            .kill_on_drop(true);
        command
    }
}

async fn listen(errors: ChildStderr, shared: &Shared) -> String {
    let mut said = String::new();
    let mut lines = Lines::new(errors);
    while let Ok(Some(line)) = lines.next().await {
        tell(shared, &line);
        if said.len() + line.len() < LONGEST_SAID {
            said.push_str(&line);
            said.push('\n');
        }
    }
    clean(&said)
}

async fn read(output: ChildStdout) -> std::io::Result<String> {
    let mut answer = Vec::new();
    // Dropped at the end: a command that says more stops there.
    output.take(LONGEST_ANSWER).read_to_end(&mut answer).await?;
    Ok(String::from_utf8_lossy(&answer).into_owned())
}

fn failure(said: String) -> Error {
    Error::Program {
        program: "rex",
        said,
    }
}
