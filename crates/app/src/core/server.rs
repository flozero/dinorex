//! Starting the Rex server from the app, and starting it again.

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long a server that stops can take.
const STOPS_WITHIN: Duration = Duration::from_secs(30);

/// More than a restart takes at worst: the question to the server, the stop, the wait for its
/// process, then three starts.
const RESTARTS_WITHIN: Duration = Duration::from_secs(180);

/// What the user should know after it went well, or why it did not.
pub type Done = Result<Option<String>, String>;

/// Leaves the server running on its own. Without the options, if it does not start with them: the
/// user needs a server more than its options.
pub fn start(socket: &Path, options: &[String]) -> Done {
    let Err(why) = run(socket, "start", options) else {
        return Ok(None);
    };
    if options.is_empty() || run(socket, "start", &[]).is_err() {
        return Err(why);
    }
    Ok(Some(format!(
        "The Rex server runs without its options. With them: {why}"
    )))
}

/// Starts it once the process of the one before has ended: until then the command would find it
/// running, and do nothing.
pub fn start_after(before: u32, socket: &Path, options: &[String]) -> Done {
    let process = format!("/proc/{before}");
    let end = Instant::now() + STOPS_WITHIN;
    while Path::new(&process).exists() {
        if Instant::now() > end {
            return Err("The Rex server does not stop.".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    // What the one before leaves behind can be in the way for a moment.
    match run(socket, "start", options) {
        Ok(()) => Ok(None),
        Err(_) => start(socket, options),
    }
}

/// Every program of the server ends.
pub fn stop(socket: &Path) -> Result<(), String> {
    run(socket, "stop", &[])
}

/// Every program of the server ends. Its sessions come back, with new shells. `running`: its
/// process, when it is known.
pub fn restart(running: Option<u32>, socket: &Path, options: &[String]) -> Done {
    match (stop(socket), running) {
        // The command gives up after a moment, and the server can still stop after that.
        (Err(why), Some(running)) => start_after(running, socket, options).map_err(|_| why),
        (Err(why), None) => Err(why),
        (Ok(()), Some(running)) => start_after(running, socket, options),
        (Ok(()), None) => start(socket, options),
    }
}

/// The commands that run now.
static RUNNING: Mutex<usize> = Mutex::new(0);
static ENDED: Condvar = Condvar::new();

/// While there is one, the app does not end: a server that it stops must start again.
pub struct Running(());

impl Running {
    pub fn new() -> Self {
        *RUNNING.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        Self(())
    }

    /// Waits until there is none.
    pub fn wait_for_all() {
        let running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = ENDED.wait_timeout_while(running, RESTARTS_WITHIN, |running| *running > 0);
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        *RUNNING.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
        ENDED.notify_all();
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_waits_for_a_command_that_runs() {
        const TIME: Duration = Duration::from_millis(50);
        let (running, start) = (Running::new(), Instant::now());
        let command = std::thread::spawn(move || {
            std::thread::sleep(TIME);
            drop(running);
        });
        Running::wait_for_all();
        assert!(start.elapsed() >= TIME);
        command.join().unwrap();
    }
}
