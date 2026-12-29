//! Addresses of the network plugins of Rex. Only the `rex` command knows them, so it stays open
//! and carries a socket of a private folder to the server.

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, ChildStderr, Command};
use tokio::sync::Mutex;
use tokio::time::{Instant, sleep};

use super::Programs;
use super::folder::PrivateFolder;
use super::ssh::{clean, script::socket, tell};
use crate::address::PluginAddress;
use crate::shared::Shared;
use crate::{Error, Result};

/// The user may have to sign in with the link that the plugin prints.
const PATIENCE: &str = "5m";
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
        let found = socket(&self.output(&args, shared).await?);
        // The command would read the colon as the end of the path.
        let found = found.filter(|path| !path.contains(':'));
        found.ok_or(Error::Unreachable(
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
        let (said, output) = tokio::join!(listen(errors, shared), process.wait_with_output());
        let output = output?;
        match output.status.success() {
            true => Ok(String::from_utf8_lossy(&output.stdout).into_owned()),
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
    let mut lines = BufReader::new(errors).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        tell(shared, &line);
        said.push_str(&line);
        said.push('\n');
    }
    clean(&said)
}

fn failure(said: String) -> Error {
    Error::Program {
        program: "rex",
        said,
    }
}
