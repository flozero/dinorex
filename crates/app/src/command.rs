//! Runs a program that could hang, for no longer than a limit.

use std::io::{self, ErrorKind, Read};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

pub struct Said {
    pub output: Vec<u8>,
    pub errors: Vec<u8>,
}

/// Waits for the end of the program. Not for the thread of the interface.
pub fn run(command: &mut Command, limit: Duration) -> io::Result<Said> {
    let pipes = command.stdin(Stdio::null());
    let pipes = pipes.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = pipes.spawn()?;
    let (output, errors) = (child.stdout.take(), child.stderr.take());
    let (said, all) = mpsc::channel();
    thread::spawn(move || {
        // Nobody listens once the limit has passed.
        let _ = said.send(read(output).and_then(|output| {
            let errors = read(errors)?;
            Ok(Said { output, errors })
        }));
    });
    let said = all.recv_timeout(limit);
    if said.is_err() {
        child.kill()?;
    }
    child.wait()?;
    said.unwrap_or_else(|_| Err(ErrorKind::TimedOut.into()))
}

fn read(pipe: Option<impl Read>) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    if let Some(mut pipe) = pipe {
        pipe.read_to_end(&mut bytes)?;
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn shell(script: &str, limit: Duration) -> io::Result<Said> {
        run(Command::new("sh").args(["-c", script]), limit)
    }

    #[test]
    fn what_a_program_says_is_read() {
        let said = shell("echo out; echo bad >&2", Duration::from_secs(10)).unwrap();
        assert_eq!(
            (said.output, said.errors),
            (b"out\n".to_vec(), b"bad\n".to_vec())
        );
    }

    #[test]
    fn a_program_that_hangs_is_stopped() {
        let start = Instant::now();
        // The shell ends at once, and the one it started keeps the pipes.
        for script in ["exec sleep 5", "sleep 5 & sleep 5"] {
            let said = shell(script, Duration::from_millis(100));
            assert_eq!(
                said.err().map(|error| error.kind()),
                Some(ErrorKind::TimedOut)
            );
        }
        assert!(start.elapsed() < Duration::from_secs(3));
    }
}
