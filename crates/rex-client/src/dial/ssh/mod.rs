//! `ssh://` hosts, through the user's own `ssh` and its settings.
//!
//! One `ssh` stays open for each host. On the other side it runs a small script that finds the
//! Rex server, and it carries a socket of a private folder to the one of that server.

pub(super) mod ask;
pub(super) mod script;

use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::sync::{Arc, Mutex as SyncMutex};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWriteExt};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;
use tokio::time::{Instant, sleep, sleep_until, timeout};

use self::ask::Questions;
use self::script::Said;
use super::Programs;
use super::folder::PrivateFolder;
use super::lines::Lines;
use crate::address::SshAddress;
use crate::shared::{Shared, lock};
use crate::{Error, Result};

/// How long the other side may stay silent while nobody has something to do.
const SILENCE: Duration = Duration::from_secs(45);
/// The same once the user is in. Starting a server takes a moment.
const LOOKING: Duration = Duration::from_secs(20);
/// All that a connection can take without a question to the user. They may have to do something
/// elsewhere, such as in a browser.
const PATIENCE: Duration = Duration::from_secs(5 * 60);
const LONGEST_SAID: usize = 8 * 1024;
/// Lines of `ssh` that ask nothing of the user.
const CHATTER: [&str; 2] = ["Warning: Permanently added", "** "];

pub(super) struct Ssh {
    address: SshAddress,
    programs: Programs,
    running: Mutex<Option<Running>>,
}

struct Running {
    process: Child,
    /// Closing it ends the script, then `ssh`.
    input: ChildStdin,
    lines: Lines<ChildStdout>,
    folder: PrivateFolder,
    /// What `ssh` printed.
    said: Arc<SyncMutex<String>>,
    /// The socket over there, and the one that leads to it here.
    carried: Option<(String, PathBuf)>,
    sockets: u32,
}

impl Ssh {
    pub fn new(address: SshAddress, programs: Programs) -> Self {
        Ssh {
            address,
            programs,
            running: Mutex::default(),
        }
    }

    /// A socket of this computer that leads to the server. The `ssh` of the last time is used
    /// again if it still answers: the user is not asked twice.
    pub async fn socket(&self, shared: &Arc<Shared>) -> Result<PathBuf> {
        let mut slot = self.running.lock().await;
        if let Some(mut running) = slot.take()
            && let Ok(found) = running.look_again().await
        {
            let socket = self.carry(&mut running, found).await;
            *slot = Some(running);
            return socket;
        }
        let started = self.start(shared).await;
        shared.edit_way(|way| *way = Default::default());
        let (mut running, found) = started?;
        let socket = self.carry(&mut running, found).await;
        *slot = Some(running);
        socket
    }

    pub async fn hang_up(&self) {
        self.running.lock().await.take();
    }

    /// Connects, with the questions that it takes.
    async fn start(&self, shared: &Arc<Shared>) -> Result<(Running, Said)> {
        let folder = PrivateFolder::new()?;
        let questions = folder.path().join("ask");
        let mut asking = Questions::listen(&questions)?;
        let mut command = self.command(&folder.path().join("ctl"));
        ask::set_up(&mut command, &self.programs.asker, &questions);
        let mut process = command.spawn().map_err(|error| Error::Program {
            program: "ssh",
            said: error.to_string(),
        })?;
        let mut input = process.stdin.take().ok_or(Error::Closed)?;
        let output = process.stdout.take().ok_or(Error::Closed)?;
        let errors = process.stderr.take().ok_or(Error::Closed)?;
        let said = Arc::new(SyncMutex::new(String::new()));
        tokio::spawn(listen(errors, said.clone(), shared.clone()));
        let script = match self.address.socket {
            Some(_) => script::STAY,
            None => script::FIND_REX,
        };
        // `ssh` that ended says why below.
        let _ = input.write_all(script.as_bytes()).await;
        let mut running = Running {
            process,
            input,
            lines: Lines::new(output),
            folder,
            said,
            carried: None,
            sockets: 0,
        };
        let found = running.enter(&mut asking, shared).await?;
        Ok((running, found))
    }

    fn command(&self, control: &Path) -> Command {
        let mut command = Command::new(&self.programs.ssh);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .arg("-T")
            .arg("-S")
            .arg(control);
        for option in [
            // Our own connection, whatever the settings say about sharing one.
            "ControlMaster=yes",
            "ControlPersist=no",
            // The tunnels of the settings are for the terminals of the user.
            "ClearAllForwardings=yes",
            "RemoteCommand=none",
            "StdinNull=no",
            "ForkAfterAuthentication=no",
            "SessionType=default",
            "BatchMode=no",
            "NumberOfPasswordPrompts=3",
            "ConnectTimeout=20",
            "LogLevel=INFO",
        ] {
            command.arg("-o").arg(option);
        }
        if let Some(agent) = &self.programs.ssh_agent {
            command.env("SSH_AUTH_SOCK", agent);
            command.arg("-o").arg("IdentityAgent=SSH_AUTH_SOCK");
        }
        if let Some(port) = self.address.port {
            command.arg("-p").arg(port.to_string());
        }
        if let Some(user) = &self.address.user {
            command.arg("-l").arg(user);
        }
        command.arg("--").arg(&self.address.host).arg("sh");
        command
    }

    /// Makes the socket of this computer that leads to the one that was found.
    async fn carry(&self, running: &mut Running, found: Said) -> Result<PathBuf> {
        let there = match (found, &self.address.socket) {
            (_, Some(socket)) => socket.clone(),
            (Said::Server(Some(socket)), _) => socket,
            (Said::NoRex, _) => return Err(Error::NoRex),
            (Said::NoAutostart, _) => return Err(Error::NoAutostart),
            _ => return Err(running.failure("ssh")),
        };
        if let Some((carried, here)) = &running.carried
            && *carried == there
        {
            return Ok(here.clone());
        }
        running.sockets += 1;
        let here = running
            .folder
            .path()
            .join(format!("rex{}", running.sockets));
        // Both are plain paths: see `is_plain_path`.
        let forward = format!("{}:{there}", here.display());
        let mut command = Command::new(&self.programs.ssh);
        command
            // It only talks to the first one: no settings, and the name does not count.
            .args(["-F", "/dev/null", "-O", "forward", "-S"])
            .arg(running.folder.path().join("ctl"))
            .arg("-L")
            .arg(forward)
            .args(["--", "dinorex"])
            .stdin(Stdio::null())
            .kill_on_drop(true);
        let output = timeout(LOOKING, command.output()).await;
        let output = output.map_err(|_| Error::Unreachable("no answer in time".into()))??;
        if !output.status.success() {
            return Err(Error::Program {
                program: "ssh",
                said: clean(&String::from_utf8_lossy(&output.stderr)),
            });
        }
        running.carried = Some((there, here.clone()));
        Ok(here)
    }
}

impl Running {
    /// Waits for the user to be in, then for the script. The time of the user does not count.
    async fn enter(&mut self, asking: &mut Questions, shared: &Arc<Shared>) -> Result<Said> {
        let mut end = Instant::now() + SILENCE;
        let mut last_end = Instant::now() + PATIENCE;
        let mut is_in = false;
        loop {
            tokio::select! {
                line = self.lines.next() => {
                    let Ok(Some(line)) = line else {
                        return Err(self.ended(asking.asked, is_in).await);
                    };
                    match script::read(&line) {
                        Some(Said::In) if !is_in => {
                            is_in = true;
                            end = Instant::now() + LOOKING;
                        }
                        Some(found) if is_in && found != Said::In => return Ok(found),
                        _ => {}
                    }
                }
                question = asking.next() => {
                    if let Err(error) = asking.pass(question?, shared).await {
                        log::info!("a question of ssh went away: {error}");
                    }
                    end = Instant::now() + SILENCE;
                    last_end = Instant::now() + PATIENCE;
                }
                _ = sleep_until(end) => {
                    // It said what the user has to do elsewhere, such as in a browser.
                    if !is_in && end < last_end && !lock(&self.said).is_empty() {
                        end = last_end.min(end + SILENCE);
                        continue;
                    }
                    let said = clean(&lock(&self.said));
                    return Err(match !is_in && has_link(&said) {
                        true => Error::NotSignedIn { said },
                        false => Error::Unreachable("no answer in time".into()),
                    });
                }
            }
        }
    }

    async fn look_again(&mut self) -> Result<Said> {
        if self.process.try_wait()?.is_some() {
            return Err(Error::ConnectionLost);
        }
        lock(&self.said).clear();
        self.input.write_all(b"\n").await?;
        let answer = async {
            while let Some(line) = self.lines.next().await? {
                if let Some(found) = script::read(&line) {
                    return Ok(found);
                }
            }
            Err(Error::ConnectionLost)
        };
        let answer = timeout(LOOKING, answer).await;
        answer.map_err(|_| Error::ConnectionLost)?
    }

    /// Why `ssh` stopped before the script said something.
    async fn ended(&mut self, asked: bool, is_in: bool) -> Error {
        let status = timeout(Duration::from_secs(2), self.process.wait()).await;
        // Its last words can come just after its end.
        sleep(Duration::from_millis(50)).await;
        let said = clean(&lock(&self.said));
        let code = status.ok().and_then(Result::ok).and_then(code_of);
        if !is_in && code == Some(255) && (asked || is_refusal(&said)) {
            return Error::Denied { said };
        }
        if !is_in && has_link(&said) {
            return Error::NotSignedIn { said };
        }
        Error::Program {
            program: "ssh",
            said,
        }
    }

    fn failure(&self, program: &'static str) -> Error {
        Error::Program {
            program,
            said: clean(&lock(&self.said)),
        }
    }
}

fn code_of(status: ExitStatus) -> Option<i32> {
    status.code()
}

/// `ssh` says no the same way each time: asking again could lock the account.
fn is_refusal(said: &str) -> bool {
    [
        "Permission denied",
        "Host key verification failed",
        "Too many authentication failures",
    ]
    .iter()
    .any(|refusal| said.contains(refusal))
}

/// Whether the other side asked the user to sign in with a browser.
pub(super) fn has_link(said: &str) -> bool {
    said.contains("https://")
}

/// Keeps what `ssh` prints, and shows it while the user waits.
async fn listen(errors: impl AsyncRead + Unpin, said: Arc<SyncMutex<String>>, shared: Arc<Shared>) {
    let mut lines = Lines::new(errors);
    while let Ok(Some(line)) = lines.next().await {
        if CHATTER.iter().any(|chatter| line.starts_with(chatter)) {
            continue;
        }
        add(&mut lock(&said), &line);
        // Once connected, nobody looks at it.
        if shared.link().is_err() {
            tell(&shared, &line);
        }
    }
}

/// Shows a line of the program that leads to the server.
pub(super) fn tell(shared: &Shared, line: &str) {
    shared.edit_way(|way| add(&mut way.said, line));
}

fn add(said: &mut String, line: &str) {
    if said.len() + line.len() < LONGEST_SAID {
        said.push_str(&clean(line));
        said.push('\n');
    }
}

/// The text without what a terminal would obey. It comes from another computer.
pub(super) fn clean(text: &str) -> String {
    let is_shown = |c: &char| !c.is_control() || *c == '\n' || *c == '\t';
    let text: String = text.chars().filter(is_shown).collect();
    text.trim().to_owned()
}

#[cfg(test)]
mod tests;
