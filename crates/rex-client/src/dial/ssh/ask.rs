//! The questions of `ssh`. It runs a program for each one, and reads the answer in its output.
//! That program is this one again: it passes the question to the first through a socket that only
//! this user can open. So an answer is never in a file nor in the arguments of a program.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream as BlockingStream;
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::process::Command;

use crate::shared::Shared;
use crate::way::QuestionKind;
use crate::{Error, Result};

/// The path of the socket, in the environment of `ssh`.
const SOCKET: &str = "DINOREX_SSH_QUESTIONS";
/// What `ssh` says about its question: `confirm`, or `none` when it only tells something.
const HINT: &str = "SSH_ASKPASS_PROMPT";
const LONGEST: u64 = 16 * 1024;

#[derive(Serialize, Deserialize)]
struct Asked {
    text: String,
    hint: String,
}

/// Call it first in `main`. When `ssh` started this program to ask something, it asks the user
/// and gives the exit code to leave with. Else it does nothing.
pub fn answer_ssh() -> Option<u8> {
    let socket = std::env::var_os(SOCKET)?;
    let text = std::env::args().nth(1).unwrap_or_default();
    let hint = std::env::var(HINT).unwrap_or_default();
    let answer = pass_on(Path::new(&socket), &Asked { text, hint });
    // Without an answer, `ssh` reads the exit code as no.
    let printed = answer.and_then(|answer| std::io::stdout().write_all(&answer));
    Some(printed.is_err().into())
}

fn pass_on(socket: &Path, asked: &Asked) -> std::io::Result<Vec<u8>> {
    let mut stream = BlockingStream::connect(socket)?;
    let mut line = serde_json::to_vec(asked)?;
    line.push(b'\n');
    stream.write_all(&line)?;
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer)?;
    match answer.is_empty() {
        true => Err(std::io::ErrorKind::UnexpectedEof.into()),
        false => Ok(answer),
    }
}

/// Makes `ssh` ask through this socket instead of a terminal.
pub(super) fn set_up(command: &mut Command, asker: &Path, socket: &Path) {
    command
        .env("SSH_ASKPASS", asker)
        .env("SSH_ASKPASS_REQUIRE", "force")
        .env(SOCKET, socket)
        .env_remove(HINT);
}

/// Shows the questions to the user, one after the other.
pub(super) struct Questions {
    listener: UnixListener,
    last: String,
    /// The user was asked something for this connection.
    pub asked: bool,
}

impl Questions {
    pub fn listen(socket: &Path) -> Result<Self> {
        Ok(Questions {
            listener: UnixListener::bind(socket)?,
            last: String::new(),
            asked: false,
        })
    }

    /// Waits for the next question.
    pub async fn next(&self) -> Result<UnixStream> {
        Ok(self.listener.accept().await?.0)
    }

    /// Passes it to the user, and the answer to `ssh`.
    pub async fn pass(&mut self, stream: UnixStream, shared: &Arc<Shared>) -> Result<()> {
        let mut stream = BufReader::new(stream);
        let mut line = String::new();
        (&mut stream).take(LONGEST).read_line(&mut line).await?;
        let asked: Asked = serde_json::from_str(&line).map_err(|_| Error::BadAnswer {
            method: "ssh".into(),
        })?;
        let Some(kind) = kind(&asked) else {
            // Such as a key to touch.
            super::tell(shared, &asked.text);
            return Ok(());
        };
        self.asked = true;
        let again = self.last == asked.text;
        self.last.clone_from(&asked.text);
        let answer = shared.ask(super::clean(&asked.text), kind, again);
        let mut nothing = [0];
        let answer = tokio::select! {
            answer = answer => answer.ok().flatten(),
            // The program that asks says nothing more: it ended, so `ssh` did.
            _ = stream.read(&mut nothing) => None,
        };
        shared.forget_question();
        if let Some(answer) = answer {
            stream.write_all(answer.0.as_bytes()).await?;
            stream.write_all(b"\n").await?;
        }
        Ok(())
    }
}

/// `None`: there is nothing to answer.
fn kind(asked: &Asked) -> Option<QuestionKind> {
    if asked.hint == "none" {
        return None;
    }
    if asked.text.contains("(yes/no") {
        return Some(QuestionKind::HostKey);
    }
    Some(match asked.hint.as_str() {
        "confirm" => QuestionKind::Confirm,
        _ => QuestionKind::Secret,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_what_can_be_shown_while_typing() {
        let kind = |text: &str, hint: &str| {
            kind(&Asked {
                text: text.into(),
                hint: hint.into(),
            })
        };
        assert_eq!(
            kind("alice@box's password: ", ""),
            Some(QuestionKind::Secret)
        );
        let unknown = "The authenticity of host 'box' can't be established.\n\
            Are you sure you want to continue connecting (yes/no/[fingerprint])? ";
        assert_eq!(kind(unknown, ""), Some(QuestionKind::HostKey));
        assert_eq!(
            kind("Allow use of key?", "confirm"),
            Some(QuestionKind::Confirm)
        );
        assert_eq!(kind("Confirm user presence", "none"), None);
    }
}
