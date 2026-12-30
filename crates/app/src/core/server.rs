//! Starting the Rex server from the app, and starting it again.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long a server that stops can take.
const STOPS_WITHIN: Duration = Duration::from_secs(10);

/// Leaves the server running on its own. The error is a text for the user.
pub fn start(socket: &Path) -> Result<(), String> {
    run(socket, "start", &[])
}

/// Starts it with these options, once the process of the one before has ended: until then the
/// command would find it running, and do nothing.
pub fn start_after(before: u32, socket: &Path, options: &[String]) -> Result<(), String> {
    let process = format!("/proc/{before}");
    let end = Instant::now() + STOPS_WITHIN;
    while Path::new(&process).exists() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    run(socket, "start", options)
}

/// Every program of the server ends.
pub fn stop(socket: &Path) -> Result<(), String> {
    run(socket, "stop", &[])
}

/// Every program of the server ends. Its sessions come back, with new shells.
pub fn restart(socket: &Path) -> Result<(), String> {
    stop(socket)?;
    start(socket)
}

/// Runs `rex server start` or `rex server stop`.
fn run(socket: &Path, command: &str, options: &[String]) -> Result<(), String> {
    // The command does not read `REX_SOCK` as the app does.
    let address = format!("unix://{}", socket.display());
    let output = Command::new("rex")
        .args(["--server", &address, "server", command])
        .args(options)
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
