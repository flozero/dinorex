//! A Rex server of our own for the tests, and a proxy that can cut its connections.

use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, FileTypeExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process};

/// Everything of the server lives in its own folder: never the user's server or files.
pub struct Server {
    pub folder: PathBuf,
    /// Options of the `rex` command, such as limits.
    options: &'static [&'static str],
    process: Option<Child>,
}

impl Server {
    pub fn start() -> Self {
        Self::with(&[])
    }

    pub fn with(options: &'static [&'static str]) -> Self {
        let mut server = Self::prepare(options);
        server.run();
        server
    }

    /// The folder of a server that does not run yet.
    pub fn prepare(options: &'static [&'static str]) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("dinorex-test-{}-{number}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&folder)
            .unwrap();
        for part in ["run", "home"] {
            std::fs::DirBuilder::new()
                .mode(0o700)
                .create(folder.join(part))
                .unwrap();
        }
        std::fs::write(folder.join("init.lua"), "-- empty\n").unwrap();
        Server {
            folder,
            options,
            process: None,
        }
    }

    /// Makes a script to run. The tests beside this one start programs all the time, and one could
    /// keep a file of ours open for a moment: a file open for writing cannot run. So another
    /// program writes it.
    pub fn program(&self, name: &str, text: &str) {
        let first = match text.starts_with("#!") {
            true => "",
            false => "#!/bin/sh\n",
        };
        let source = self.folder.join("program");
        std::fs::write(&source, format!("{first}{text}\n")).unwrap();
        let made = Command::new("install")
            .args(["-m", "700"])
            .args([&source, &self.folder.join(name)])
            .status();
        assert!(made.unwrap().success());
    }

    pub fn socket(&self) -> PathBuf {
        self.folder.join("rex.sock")
    }

    /// Starts the server, again after `stop`. It finds its sessions again.
    pub fn run(&mut self) {
        let folder = &self.folder;
        let log = std::fs::File::create(folder.join("server.log")).unwrap();
        let process = Command::new("rex")
            .args(["server", "run", "--listen"])
            .arg(format!("unix://{}", self.socket().display()))
            .arg("--state-dir")
            .arg(folder.join("state"))
            .arg("--config")
            .arg(folder.join("init.lua"))
            .args(self.options)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("LANG", "C.UTF-8")
            .env("SHELL", "/bin/sh")
            .env("HOME", folder.join("home"))
            .env("XDG_RUNTIME_DIR", folder.join("run"))
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .expect("the `rex` command is needed for the live tests");
        self.process = Some(process);
        let end = Instant::now() + Duration::from_secs(30);
        while !is_socket(&self.socket()) {
            assert!(Instant::now() < end, "the test server did not start");
            sleep(Duration::from_millis(20));
        }
    }

    pub fn stop(&mut self) {
        self.end(Signal::TERM);
    }

    /// It has no time to say goodbye. For the tests of the app.
    #[allow(dead_code)]
    pub fn kill(&mut self) {
        self.end(Signal::KILL);
    }

    fn end(&mut self, signal: Signal) {
        if let Some(mut process) = self.process.take() {
            let pid = Pid::from_child(&process);
            kill_process(pid, signal).unwrap();
            process.wait().unwrap();
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn is_socket(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|file| file.file_type().is_socket())
}

type Streams = Arc<Mutex<Vec<UnixStream>>>;

/// Stands between a client and the server.
pub struct Proxy {
    pub socket: PathBuf,
    streams: Streams,
    fate: Arc<Mutex<Fate>>,
}

/// What happens to the messages of the client.
#[derive(Clone, Copy)]
enum Fate {
    Arrives,
    /// Each one takes this long.
    Late(Duration),
    /// Waits for `release`.
    Held,
    Lost,
    /// This many more arrive, then the connection is cut: before the last one, or before the
    /// answer to it.
    CutAfter(usize, Lost),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lost {
    Request,
    Answer,
}

impl Proxy {
    pub fn start(server: &Server) -> Self {
        let socket = server.folder.join("proxy.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let streams = Streams::default();
        let target = server.socket();
        let open = streams.clone();
        let fate = Arc::new(Mutex::new(Fate::Arrives));
        let requests = fate.clone();
        std::thread::spawn(move || {
            for client in listener.incoming() {
                let Ok(client) = client else { return };
                let Ok(server) = UnixStream::connect(&target) else {
                    continue;
                };
                copy(&client, &server, Some(requests.clone()));
                copy(&server, &client, None);
                open.lock().unwrap().extend([client, server]);
            }
        });
        Proxy {
            socket,
            streams,
            fate,
        }
    }

    /// Loses what the client says from now on, until the cut.
    pub fn mute(&self) {
        *self.fate.lock().unwrap() = Fate::Lost;
    }

    /// Keeps what the client says from now on, until `release`.
    pub fn hold(&self) {
        *self.fate.lock().unwrap() = Fate::Held;
    }

    pub fn release(&self) {
        *self.fate.lock().unwrap() = Fate::Arrives;
    }

    /// Makes each message of the client take this long.
    pub fn slow_down(&self, delay: Duration) {
        *self.fate.lock().unwrap() = Fate::Late(delay);
    }

    /// Cuts the connection at one of the next messages of the client.
    pub fn cut_after(&self, messages: usize, lost: Lost) {
        *self.fate.lock().unwrap() = Fate::CutAfter(messages, lost);
    }

    /// Whether the message of `cut_after` came.
    pub fn was_cut(&self) -> bool {
        !matches!(*self.fate.lock().unwrap(), Fate::CutAfter(..))
    }

    /// Cuts nothing any more. Returns `was_cut`.
    pub fn cut_no_more(&self) -> bool {
        let mut fate = self.fate.lock().unwrap();
        !matches!(
            std::mem::replace(&mut *fate, Fate::Arrives),
            Fate::CutAfter(..)
        )
    }

    /// How many connections came since the last `cut`.
    pub fn connections(&self) -> usize {
        self.streams.lock().unwrap().len() / 2
    }

    /// Cuts every connection without a word, as a network does.
    pub fn cut(&self) {
        for stream in self.streams.lock().unwrap().drain(..) {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        *self.fate.lock().unwrap() = Fate::Arrives;
    }
}

/// `fate` is the one of the messages, when the client sends them.
fn copy(from: &UnixStream, to: &UnixStream, fate: Option<Arc<Mutex<Fate>>>) {
    let (mut from, mut to) = (from.try_clone().unwrap(), to.try_clone().unwrap());
    std::thread::spawn(move || {
        let mut buffer = [0; 64 * 1024];
        while let Ok(count @ 1..) = from.read(&mut buffer) {
            let now = fate
                .as_ref()
                .map(|fate| next_fate(&mut fate.lock().unwrap()));
            match now.unwrap_or(Fate::Arrives) {
                Fate::Lost => continue,
                Fate::Late(delay) => sleep(delay),
                Fate::Held => {
                    let is_held = || {
                        let fate = fate.as_ref().map(|fate| *fate.lock().unwrap());
                        matches!(fate, Some(Fate::Held))
                    };
                    while is_held() {
                        sleep(Duration::from_millis(1));
                    }
                }
                Fate::CutAfter(0, Lost::Request) => break,
                Fate::CutAfter(0, Lost::Answer) => {
                    let _ = from.shutdown(std::net::Shutdown::Write);
                    let _ = to.write_all(&buffer[..count]);
                    // The server has the time to do it.
                    sleep(Duration::from_millis(30));
                    break;
                }
                Fate::Arrives | Fate::CutAfter(..) => {}
            }
            if to.write_all(&buffer[..count]).is_err() {
                break;
            }
        }
        let _ = from.shutdown(std::net::Shutdown::Both);
        let _ = to.shutdown(std::net::Shutdown::Both);
    });
}

/// The fate of this message. Changes the one of the next.
fn next_fate(fate: &mut Fate) -> Fate {
    let now = *fate;
    match now {
        Fate::CutAfter(0, _) => *fate = Fate::Arrives,
        Fate::CutAfter(left, lost) => *fate = Fate::CutAfter(left - 1, lost),
        _ => {}
    }
    now
}
