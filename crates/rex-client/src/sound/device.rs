//! The sound devices of this computer, through `pw-cat`, a program of PipeWire. It converts the
//! rates and follows the device that the user chose. It stops with its pipe, so a microphone
//! cannot stay open after us, even when we are killed.

use std::io;
use std::path::PathBuf;
use std::process::Stdio;

use bytes::Bytes;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

use super::Kind;
use crate::{Error, Result};

/// 20 ms of the microphone: 16 000 samples a second.
const RECORDED: usize = 640;
/// How much sound waits in the pipe to the speaker: 85 ms.
const PIPE: usize = 16 * 1024;

/// Which device to use. By default, the one that the user chose for the desktop.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    /// The `node.name` of a PipeWire device. The default one takes its place when it is not there.
    pub name: Option<String>,
    /// The socket of another PipeWire than the one of the user, for the tests.
    pub pipewire: Option<PathBuf>,
}

pub(super) struct Recorder {
    process: Child,
    sound: ChildStdout,
}

pub(super) struct Player {
    process: Child,
    sound: ChildStdin,
}

fn command(kind: Kind, device: &Device) -> Command {
    let mut command = Command::new("pw-cat");
    let (direction, rate, channels) = match kind {
        Kind::Microphone => ("--record", "16000", "1"),
        Kind::Speaker => ("--playback", "48000", "2"),
    };
    command.args([direction, "--raw", "--format", "s16", "--latency", "20ms"]);
    command.args(["--rate", rate, "--channels", channels]);
    command.args(["--media-role", "Communication", "--properties"]);
    command.arg(r#"{ application.name = "dinorex", node.name = "dinorex" }"#);
    if let Some(name) = &device.name {
        command.arg("--target").arg(name);
    }
    if let Some(socket) = &device.pipewire {
        command.arg("--remote").arg(socket);
    }
    command.arg("-").kill_on_drop(true);
    command.stdin(Stdio::null()).stdout(Stdio::null());
    command.stderr(Stdio::piped());
    command
}

fn start(command: &mut Command) -> Result<Child> {
    command.spawn().map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => {
            Error::Unable("the program pw-cat of PipeWire is not installed".into())
        }
        _ => Error::Unable(format!("cannot start pw-cat: {error}")),
    })
}

/// Why the program ended.
async fn reason(process: &mut Child) -> Error {
    let mut text = String::new();
    if let Some(errors) = &mut process.stderr {
        // It ended, so there is an end to this too.
        let _ = errors.take(4096).read_to_string(&mut text).await;
    }
    log::warn!("pw-cat ended: {}", text.trim());
    Error::Unable("PipeWire could not open the sound device".into())
}

impl Recorder {
    pub fn open(device: &Device) -> Result<Recorder> {
        let mut process = start(command(Kind::Microphone, device).stdout(Stdio::piped()))?;
        let sound = process.stdout.take().ok_or(Error::Closed)?;
        Ok(Recorder { process, sound })
    }

    /// The next 20 ms.
    pub async fn next(&mut self) -> Result<Bytes> {
        let mut part = vec![0; RECORDED];
        match self.sound.read_exact(&mut part).await {
            Ok(_) => Ok(part.into()),
            Err(_) => Err(reason(&mut self.process).await),
        }
    }

    /// Returns once nothing records any more.
    pub async fn close(mut self) {
        let _ = self.process.kill().await;
    }
}

impl Player {
    pub fn open(device: &Device) -> Result<Player> {
        let mut process = start(command(Kind::Speaker, device).stdin(Stdio::piped()))?;
        let sound = process.stdin.take().ok_or(Error::Closed)?;
        // The rest would be heard late.
        let _ = rustix::pipe::fcntl_setpipe_size(&sound, PIPE);
        Ok(Player { process, sound })
    }

    pub async fn play(&mut self, part: &[u8]) -> Result<()> {
        match self.sound.write_all(part).await {
            Ok(()) => Ok(()),
            Err(_) => Err(reason(&mut self.process).await),
        }
    }

    /// Waits until the program ends, which it only does when something is wrong.
    pub async fn ended(&mut self) -> Error {
        let _ = self.process.wait().await;
        reason(&mut self.process).await
    }

    pub async fn close(mut self) {
        let _ = self.process.kill().await;
    }
}
