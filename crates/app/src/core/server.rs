//! Starting the Rex server from the app, and starting it again.

use std::path::Path;
use std::process::{Command, Stdio};

/// Leaves the server running on its own. The error is a text for the user.
pub fn start(socket: &Path) -> Result<(), String> {
    run(socket, "start")
}

/// Every program of the server ends.
pub fn stop(socket: &Path) -> Result<(), String> {
    run(socket, "stop")
}

/// Every program of the server ends. Its sessions come back, with new shells.
pub fn restart(socket: &Path) -> Result<(), String> {
    stop(socket)?;
    run(socket, "start")
}

/// Runs `rex server start` or `rex server stop`.
fn run(socket: &Path, command: &str) -> Result<(), String> {
    // The command does not read `REX_SOCK` as the app does.
    let address = format!("unix://{}", socket.display());
    let output = Command::new("rex")
        .args(["--server", &address, "server", command])
        .stdin(Stdio::null())
        // Programs in the terminals choose their driver themselves.
        .env_remove(crate::gpu::SKIPPED)
        .output();
    let output = match output {
        Ok(output) => output,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err("The rex command is not installed.".into());
        }
        Err(error) => return Err(format!("The rex command does not start: {error}.")),
    };
    if output.status.success() {
        return Ok(());
    }
    let message = String::from_utf8_lossy(&output.stderr);
    let last = message.lines().rfind(|line| !line.trim().is_empty());
    Err(last.map_or(format!("The Rex server did not {command}."), str::to_owned))
}
