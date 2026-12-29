//! One dinorex per session: a second launch wakes the first one and stops.
//!
//! The second one connects to the socket of the first, says what it is asked for, and waits for a
//! byte: it is done.
//! If the connection ends without it, the first one was stopping, and the second takes its place.

use crate::request::{LONGEST, Message, Request};
use futures::StreamExt;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use std::fs::{File, Permissions};
use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::PermissionsExt;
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

/// Another launch of dinorex, which waits for the answer.
pub struct Launch {
    stream: UnixStream,
    pub message: Message,
}

impl Launch {
    /// `None` when the other program says something else.
    fn read(stream: UnixStream) -> Option<Self> {
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        let mut message = Vec::new();
        (&stream).take(LONGEST).read_to_end(&mut message).ok()?;
        let message = Message::read(&message)?;
        Some(Self { stream, message })
    }

    pub fn answer(mut self) {
        // It fails only when the other one no longer waits.
        let _ = self.stream.write_all(b"\n");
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
pub fn claim(request: &Request) -> Instance {
    let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") else {
        return Instance::First(no_launches());
    };
    claim_in(&PathBuf::from(runtime), request).unwrap_or_else(|error| {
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

fn claim_in(runtime: &Path, request: &Request) -> io::Result<Instance> {
    let socket = runtime.join("dinorex.sock");
    let lock = File::create(runtime.join("dinorex.lock"))?;
    let end = Instant::now() + PATIENCE;
    loop {
        match lock.try_lock() {
            Ok(()) => break,
            Err(std::fs::TryLockError::WouldBlock) => {
                if wake(&socket, request).is_ok() || Instant::now() > end {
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
    std::fs::set_permissions(&socket, Permissions::from_mode(0o600))?;
    let (sender, receiver) = unbounded();
    thread::spawn(move || {
        for connection in listener.incoming() {
            if let Ok(connection) = connection
                && let Some(launch) = Launch::read(connection)
                && sender.unbounded_send(launch).is_err()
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

/// Asks that of the first instance, and waits for its answer.
fn wake(socket: &Path, request: &Request) -> io::Result<()> {
    let mut first = UnixStream::connect(socket)?;
    first.write_all(&Message::new(request.clone()).write())?;
    first.shutdown(Shutdown::Write)?;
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

        let Instance::First(mut launches) = claim_in(&folder, &Request::Show).unwrap() else {
            panic!("nothing runs yet");
        };
        let socket = folder.join("dinorex.sock");
        let mode = std::fs::metadata(&socket).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        // Anything else is dropped without an answer.
        let mut stranger = UnixStream::connect(&socket).unwrap();
        stranger.write_all(b"\nrm -rf").unwrap();
        stranger.shutdown(Shutdown::Write).unwrap();
        assert_eq!(stranger.read(&mut [0]).unwrap(), 0);
        let claim = || {
            let folder = folder.clone();
            thread::spawn(move || claim_in(&folder, &Request::ToggleVisibility).unwrap())
        };
        let second = claim();
        let launch = block_on(launches.next()).unwrap();
        assert_eq!(launch.message.request, Request::ToggleVisibility);
        launch.answer();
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
