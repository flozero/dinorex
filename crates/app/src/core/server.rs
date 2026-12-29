//! Starting the Rex server from the app.

use std::path::Path;
use std::process::{Command, Stdio};

/// Runs `rex server start`, which leaves the server running on its own and returns. The error is
/// a text for the user.
pub fn start(socket: &Path) -> Result<(), String> {
    // The command does not read `REX_SOCK` as the app does.
    let address = format!("unix://{}", socket.display());
    let output = Command::new("rex")
        .args(["--server", &address, "server", "start"])
        .stdin(Stdio::null())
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
    Err(last.unwrap_or("The Rex server did not start.").to_owned())
}
