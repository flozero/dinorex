//! One dinorex per session: a second launch wakes the first one and stops.

use futures::StreamExt;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use std::fs::File;
use std::io;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::thread;

pub enum Instance {
    First(Launches),
    AlreadyRunning,
}

/// The later launches of dinorex.
pub struct Launches {
    receiver: UnboundedReceiver<()>,
    /// Held for as long as the app runs. The system frees it after a crash.
    _lock: Option<File>,
}

impl Launches {
    /// Waits for the next launch. False when there will be none.
    pub async fn next(&mut self) -> bool {
        self.receiver.next().await.is_some()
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
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => {
            // Connecting is the whole message. It fails only while the first one starts or stops.
            let _ = UnixStream::connect(socket);
            return Ok(Instance::AlreadyRunning);
        }
        Err(std::fs::TryLockError::Error(error)) => return Err(error),
    }

    // Left by an instance that crashed: the lock says that nobody listens.
    if socket.exists() {
        std::fs::remove_file(&socket)?;
    }
    let listener = UnixListener::bind(&socket)?;
    let (sender, receiver) = unbounded();
    thread::spawn(move || {
        for connection in listener.incoming() {
            if connection.is_ok() && sender.unbounded_send(()).is_err() {
                break;
            }
        }
    });
    Ok(Instance::First(Launches {
        receiver,
        _lock: Some(lock),
    }))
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
        let second = claim_in(&folder).unwrap();
        assert!(matches!(second, Instance::AlreadyRunning));
        assert!(block_on(launches.next()));

        drop(launches);
        let third = claim_in(&folder).unwrap();
        assert!(matches!(third, Instance::First(_)));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
