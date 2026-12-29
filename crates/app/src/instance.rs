//! One dinorex per session: a second launch wakes the first one and stops.
//!
//! The second one connects to the socket of the first, and waits for a byte: a window is there.
//! If the connection ends without it, the first one was stopping, and the second takes its place.

use futures::StreamExt;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

/// How long a launch waits for the first instance to answer or to stop.
const PATIENCE: Duration = Duration::from_secs(5);

pub enum Instance {
    First(Launches),
    AlreadyRunning,
}

/// Another launch of dinorex, which waits to hear that a window is there.
pub struct Launch(UnixStream);

impl Launch {
    pub fn answer(mut self) {
        // It fails only when the other one no longer waits.
        let _ = self.0.write_all(b"\n");
    }
}

/// The later launches of dinorex.
pub struct Launches {
    receiver: UnboundedReceiver<Launch>,
    /// Held for as long as the app runs. The system frees it after a crash.
    _lock: Option<File>,
}

impl Launches {
    /// Waits for the next launch. `None` when there will be none.
    pub async fn next(&mut self) -> Option<Launch> {
        self.receiver.next().await
    }
}

/// When the lock cannot be used, the app opens anyway.
pub fn claim() -> Instance {
    let Some(folder) = std::env::var_os("XDG_RUNTIME_DIR") else {
        return Instance::First(no_launches());
    };
    claim_in(&PathBuf::from(folder)).unwrap_or_else(|error| {
        eprintln!("dinorex: cannot tell if it is already running: {error}");
        Instance::First(no_launches())
    })
}

fn no_launches() -> Launches {
    let (_, receiver) = unbounded();
    Launches {
        receiver,
        _lock: None,
    }
}

fn claim_in(folder: &Path) -> io::Result<Instance> {
    let socket = folder.join("dinorex.sock");
    let lock = File::create(folder.join("dinorex.lock"))?;
    let end = Instant::now() + PATIENCE;
    loop {
        match lock.try_lock() {
            Ok(()) => break,
            Err(std::fs::TryLockError::WouldBlock) => {
                if wake(&socket).is_ok() || Instant::now() > end {
                    return Ok(Instance::AlreadyRunning);
                }
                // The first one starts or stops.
                thread::sleep(Duration::from_millis(20));
            }
            Err(std::fs::TryLockError::Error(error)) => return Err(error),
        }
    }

    // Left by an instance that crashed: the lock says that nobody listens.
    if socket.exists() {
        std::fs::remove_file(&socket)?;
    }
    let listener = UnixListener::bind(&socket)?;
    let (sender, receiver) = unbounded();
    thread::spawn(move || {
        for connection in listener.incoming() {
            if let Ok(connection) = connection
                && sender.unbounded_send(Launch(connection)).is_err()
            {
                break;
            }
        }
    });
    Ok(Instance::First(Launches {
        receiver,
        _lock: Some(lock),
    }))
}

/// Asks the first instance for a window, and waits for its answer.
fn wake(socket: &Path) -> io::Result<()> {
    let mut first = UnixStream::connect(socket)?;
    first.set_read_timeout(Some(PATIENCE))?;
    first.read_exact(&mut [0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::executor::block_on;

    #[test]
    fn the_second_launch_wakes_the_first() {
        let folder = std::env::temp_dir().join(format!("dinorex-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // As after a crash.
        std::fs::write(folder.join("dinorex.sock"), "").unwrap();

        let Instance::First(mut launches) = claim_in(&folder).unwrap() else {
            panic!("nothing runs yet");
        };
        let claim = || {
            let folder = folder.clone();
            thread::spawn(move || claim_in(&folder).unwrap())
        };
        let second = claim();
        block_on(launches.next()).unwrap().answer();
        assert!(matches!(second.join().unwrap(), Instance::AlreadyRunning));

        // The first one has no window any more, and has not stopped yet.
        let third = claim();
        drop(block_on(launches.next()).unwrap());
        thread::sleep(Duration::from_millis(50));
        drop(launches);
        assert!(matches!(third.join().unwrap(), Instance::First(_)));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
