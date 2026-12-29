//! One dinorex per session: a second launch wakes the first one and stops.
//!
//! The second one connects to the socket of the first, says which folder to open, if any, and
//! waits for a byte: a window is there.
//! If the connection ends without it, the first one was stopping, and the second takes its place.

use futures::StreamExt;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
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
pub struct Launch {
    stream: UnixStream,
    /// Where it wants a new tab.
    pub folder: Option<PathBuf>,
}

impl Launch {
    fn read(mut stream: UnixStream) -> Self {
        // A version from before folders says nothing, and leaves its side open.
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        let mut folder = Vec::new();
        let _ = stream.read_to_end(&mut folder);
        let folder = (!folder.is_empty()).then(|| OsString::from_vec(folder).into());
        Self { stream, folder }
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
pub fn claim(folder: Option<&Path>) -> Instance {
    let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") else {
        return Instance::First(no_launches());
    };
    claim_in(&PathBuf::from(runtime), folder).unwrap_or_else(|error| {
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

fn claim_in(runtime: &Path, folder: Option<&Path>) -> io::Result<Instance> {
    let socket = runtime.join("dinorex.sock");
    let lock = File::create(runtime.join("dinorex.lock"))?;
    let end = Instant::now() + PATIENCE;
    loop {
        match lock.try_lock() {
            Ok(()) => break,
            Err(std::fs::TryLockError::WouldBlock) => {
                if wake(&socket, folder).is_ok() || Instant::now() > end {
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
                && sender.unbounded_send(Launch::read(connection)).is_err()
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
fn wake(socket: &Path, folder: Option<&Path>) -> io::Result<()> {
    let mut first = UnixStream::connect(socket)?;
    if let Some(folder) = folder {
        first.write_all(folder.as_os_str().as_bytes())?;
    }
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

        let Instance::First(mut launches) = claim_in(&folder, None).unwrap() else {
            panic!("nothing runs yet");
        };
        let claim = || {
            let folder = folder.clone();
            thread::spawn(move || claim_in(&folder, Some(Path::new("/tmp"))).unwrap())
        };
        let second = claim();
        let launch = block_on(launches.next()).unwrap();
        assert_eq!(launch.folder.as_deref(), Some(Path::new("/tmp")));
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
