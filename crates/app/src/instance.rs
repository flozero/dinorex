//! One dinorex per session: a second launch wakes the first one and stops.
//!
//! The second one connects to the socket of the first, says what it is asked for, and waits for a
//! byte: it is done.
//! If the connection ends without it, the first one was stopping, and the second takes its place.

use crate::request::{LONGEST, Message, Request};
use futures::StreamExt;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use std::fs::{DirBuilder, File, Permissions};
use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

/// How long a launch waits for the first instance to answer or to stop.
const PATIENCE: Duration = Duration::from_secs(5);
/// A launch says what it wants at once.
const LONGEST_READ: Duration = Duration::from_millis(500);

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
    /// `None` when the other program says something else, or is too slow: the next one waits.
    fn read(mut stream: UnixStream) -> Option<Self> {
        let end = Instant::now() + LONGEST_READ;
        let mut message = Vec::new();
        let mut part = [0; 1024];
        loop {
            let left = end.checked_duration_since(Instant::now())?;
            stream.set_read_timeout(Some(left)).ok()?;
            match stream.read(&mut part).ok()? {
                0 => break,
                count => message.extend_from_slice(&part[..count]),
            }
            if message.len() > LONGEST {
                return None;
            }
        }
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
    let claimed = runtime_folder().and_then(|folder| claim_in(&folder, request));
    claimed.unwrap_or_else(|error| {
        eprintln!("dinorex: cannot tell if it is already running: {error}");
        Instance::First(no_launches())
    })
}

/// Without `XDG_RUNTIME_DIR`, the folder where it usually is, else one that only the user can
/// open.
fn runtime_folder() -> io::Result<PathBuf> {
    if let Some(folder) = std::env::var_os("XDG_RUNTIME_DIR").filter(|folder| !folder.is_empty()) {
        return Ok(folder.into());
    }
    let user = rustix::process::getuid().as_raw();
    let usual = PathBuf::from(format!("/run/user/{user}"));
    match usual.is_dir() {
        true => Ok(usual),
        false => own_folder(&std::env::temp_dir(), user),
    }
}

/// Anyone can write in the folder for temporary files: another user may have made this one.
fn own_folder(parent: &Path, user: u32) -> io::Result<PathBuf> {
    let folder = parent.join(format!("dinorex-{user}"));
    match DirBuilder::new().mode(0o700).create(&folder) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
        _ => {}
    }
    let found = std::fs::symlink_metadata(&folder)?;
    if found.is_dir() && found.uid() == user && found.mode() & 0o077 == 0 {
        return Ok(folder);
    }
    let why = format!("{} is not only for you", folder.display());
    Err(io::Error::new(io::ErrorKind::PermissionDenied, why))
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
    match std::fs::remove_file(&socket) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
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

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("dinorex-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn a_link_to_nowhere_does_not_hide_the_socket() {
        let folder = folder("link");
        let socket = folder.join("dinorex.sock");
        std::os::unix::fs::symlink(folder.join("gone"), &socket).unwrap();
        let claimed = claim_in(&folder, &Request::Show);
        assert!(matches!(claimed, Ok(Instance::First(_))));
        assert!(UnixStream::connect(&socket).is_ok());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_slow_program_does_not_hold_the_socket() {
        let (mut slow, ours) = UnixStream::pair().unwrap();
        let writes = thread::spawn(move || {
            while slow.write_all(b"a").is_ok() {
                thread::sleep(Duration::from_millis(50));
            }
        });
        let start = Instant::now();
        assert!(Launch::read(ours).is_none());
        assert!(start.elapsed() < LONGEST_READ * 2);
        writes.join().unwrap();
    }

    #[test]
    fn the_folder_must_be_only_for_the_user() {
        let parent = folder("private");
        let user = rustix::process::getuid().as_raw();
        let own = own_folder(&parent, user).unwrap();
        assert_eq!(own_folder(&parent, user).unwrap(), own);
        std::fs::set_permissions(&own, Permissions::from_mode(0o755)).unwrap();
        assert!(own_folder(&parent, user).is_err());
        std::fs::remove_dir_all(&parent).unwrap();
    }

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
