//! `ssh://` hosts, with an `sshd` of our own on this computer. Nothing here reads the user's keys,
//! settings, agent or Rex server.

use std::net::{TcpListener, TcpStream};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

use rex_client::*;

use crate::client::Client;
use crate::server::Server;

const PASSPHRASE: &str = "correct horse";

/// A port that nothing else takes before `sshd` does: the system gives the ones above 32768 to
/// any connection.
fn free_port() -> u16 {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    loop {
        let next = std::process::id() * 64 + COUNT.fetch_add(1, Ordering::Relaxed);
        let port = 10_000 + (next % 20_000) as u16;
        if TcpListener::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
}

/// Another computer: its home, its `sshd`, and the key that opens it.
struct Host {
    server: Server,
    port: u16,
    sshd: Option<Child>,
}

impl Host {
    /// `rex`: the script that stands for the command over there. `None`: there is none.
    fn start(rex: Option<&str>) -> Self {
        Self::with(rex, "")
    }

    /// `variables`: more of the environment over there, such as `A=1`.
    fn with(rex: Option<&str>, variables: &str) -> Self {
        let server = Server::prepare(&[]);
        let mut host = Host {
            server,
            port: free_port(),
            sshd: None,
        };
        host.write_files(rex, variables);
        host.open();
        host
    }

    fn folder(&self) -> &Path {
        &self.server.folder
    }

    fn write_files(&self, rex: Option<&str>, variables: &str) {
        let folder = self.folder().display().to_string();
        for (name, passphrase) in [("host_key", ""), ("key", PASSPHRASE)] {
            let made = Command::new("ssh-keygen")
                .args(["-q", "-t", "ed25519", "-N", passphrase, "-C", name, "-f"])
                .arg(self.folder().join(name))
                .status();
            assert!(made.unwrap().success());
        }
        std::fs::create_dir(self.folder().join("bin")).unwrap();
        // Only what the script over there needs, so that no other `rex` is found.
        for tool in ["sh", "tr", "sleep", "cat"] {
            std::os::unix::fs::symlink(
                format!("/usr/bin/{tool}"),
                self.folder().join("bin").join(tool),
            )
            .unwrap();
        }
        if let Some(rex) = rex {
            self.program("bin/rex", rex);
        }
        self.write(
            "sshd_config",
            &format!(
                "ListenAddress 127.0.0.1:{}\nHostKey {folder}/host_key\n\
                 AuthorizedKeysFile {folder}/key.pub\nPidFile none\nStrictModes no\nUsePAM no\n\
                 PasswordAuthentication no\nKbdInteractiveAuthentication no\nPermitUserRC no\n\
                 SetEnv HOME={folder}/home\n\
                 ForceCommand /usr/bin/env -i HOME={folder}/home XDG_RUNTIME_DIR={folder}/run \
                 PATH={folder}/bin {variables} {folder}/bin/sh\n",
                self.port
            ),
        );
        self.write(
            "ssh_config",
            &format!(
                "Host studio\n  HostName 127.0.0.1\n  Port {}\n\
                 Host *\n  IdentityFile {folder}/key\n  IdentitiesOnly yes\n  IdentityAgent none\n\
                 UserKnownHostsFile {folder}/known_hosts\n  GlobalKnownHostsFile /dev/null\n\
                 PreferredAuthentications publickey\n",
                self.port
            ),
        );
        self.program(
            "ssh",
            &format!("exec /usr/bin/ssh -F {folder}/ssh_config \"$@\""),
        );
        self.program("ask", ASK);
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.folder().join(name);
        std::fs::write(&path, text).unwrap();
        path
    }

    fn program(&self, name: &str, text: &str) {
        self.server.program(name, text);
    }

    fn open(&mut self) {
        // It wants a whole path, to start itself again.
        let sshd = Command::new("/usr/bin/sshd")
            .args(["-D", "-e", "-f"])
            .arg(self.folder().join("sshd_config"))
            .stderr(std::fs::File::create(self.folder().join("sshd.log")).unwrap())
            .stdout(Stdio::null())
            .spawn();
        self.sshd = Some(sshd.unwrap());
        let end = Instant::now() + Duration::from_secs(10);
        while TcpStream::connect(("127.0.0.1", self.port)).is_err() {
            assert!(Instant::now() < end, "sshd did not start");
            sleep(Duration::from_millis(20));
        }
    }

    /// Runs `rex server start` or `stop` over there. False when it fails.
    fn rex_server(&self, command: &str) -> bool {
        let done = Command::new("/usr/bin/rex")
            .args(["server", command])
            .env_clear()
            .env("HOME", self.folder().join("home"))
            .env("XDG_RUNTIME_DIR", self.folder().join("run"))
            .output();
        done.is_ok_and(|done| done.status.success())
    }

    /// The processes that serve the connections.
    fn sessions(&self) -> Vec<String> {
        let parent = self.sshd.as_ref().unwrap().id();
        let children = format!("/proc/{parent}/task/{parent}/children");
        let children = std::fs::read_to_string(children).unwrap();
        children.split_whitespace().map(str::to_owned).collect()
    }

    fn options(&self, address: &str) -> Options {
        Options {
            address: Address::read(address).unwrap(),
            same_computer: false,
            programs: Programs {
                ssh: self.folder().join("ssh"),
                asker: self.folder().join("ask"),
                ..Programs::default()
            },
            ..Options::default()
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        if let Some(mut sshd) = self.sshd.take() {
            let _ = sshd.kill();
            let _ = sshd.wait();
        }
        // Only here: a client that is still there would start it again.
        if self.folder().join("run/rex/server.sock").exists() {
            self.rex_server("stop");
        }
    }
}

/// What `answer_ssh` does. The test program cannot stand for the app.
const ASK: &str = r#"#!/usr/bin/python3
import json, os, socket, sys
s = socket.socket(socket.AF_UNIX)
s.connect(os.environ["DINOREX_SSH_QUESTIONS"])
asked = {"text": sys.argv[1], "hint": os.environ.get("SSH_ASKPASS_PROMPT", "")}
s.sendall(json.dumps(asked).encode() + b"\n")
answer = b""
while part := s.recv(4096):
    answer += part
sys.stdout.buffer.write(answer)
sys.exit(not answer)"#;

/// The real command. Its files are in the folder of the test, by its environment.
const REX: &str = "exec /usr/bin/rex \"$@\"";

/// Waits for a new question. Returns its number.
fn question(client: &Client, kind: QuestionKind, again: bool) -> u64 {
    let is_it = |question: &Question| question.kind == kind && question.again == again;
    client.wait("a question", |state| {
        state.way.question.as_ref().is_some_and(is_it)
    });
    client.rex.state().way.question.as_ref().unwrap().id
}

fn answer(client: &Client, id: u64, text: &str) {
    client.rex.answer_way(id, Some(Secret::new(text.into())));
}

/// Answers all that a first connection asks.
fn let_in(client: &Client) {
    answer(
        client,
        question(client, QuestionKind::HostKey, false),
        "yes",
    );
    answer(
        client,
        question(client, QuestionKind::Secret, false),
        PASSPHRASE,
    );
}

fn failure(client: &Client) -> Error {
    client.wait("the failure", |state| {
        matches!(state.connection, ConnectionState::Failed(_))
    });
    match client.rex.state().connection.clone() {
        ConnectionState::Failed(error) => error,
        other => panic!("{other:?}"),
    }
}

#[test]
#[ignore = "needs rex and sshd"]
fn the_questions_of_ssh_come_to_the_user_and_the_server_starts() {
    let host = Host::start(Some(REX));
    let client = Client::start(host.options("ssh://studio"));
    answer(
        &client,
        question(&client, QuestionKind::HostKey, false),
        "yes",
    );
    answer(
        &client,
        question(&client, QuestionKind::Secret, false),
        "wrong",
    );
    answer(
        &client,
        question(&client, QuestionKind::Secret, true),
        PASSPHRASE,
    );
    client.wait("the connection", State::is_connected);
    assert_eq!(client.rex.state().way, WayState::default());
    // A terminal takes the same way.
    let (session, block) = client.session("far", &BlockSpec::command(&["cat"]));
    let mut terminal = client.rex.open_terminal(&session, &block).unwrap();
    assert!(terminal.blocking_recv().is_some());

    assert!(host.rex_server("stop"));
    // The same `ssh` looks again: nothing more to answer.
    client.wait("the end", |state| !state.is_connected());
    client.wait("the new server", State::is_connected);
    assert_eq!(client.rex.state().way.question, None);
}

#[test]
#[ignore = "needs rex and sshd"]
fn a_declined_question_waits_for_the_user() {
    let host = Host::start(Some(REX));
    let client = Client::start(host.options("ssh://studio"));
    let id = question(&client, QuestionKind::HostKey, false);
    client.rex.answer_way(id, None);
    assert!(matches!(failure(&client), Error::Denied { .. }));
    sleep(Duration::from_secs(1));
    assert_eq!(client.rex.state().way.question, None);
    client.rex.retry_now();
    answer(
        &client,
        question(&client, QuestionKind::HostKey, false),
        "yes",
    );
    for again in [false, true, true] {
        answer(
            &client,
            question(&client, QuestionKind::Secret, again),
            "wrong",
        );
    }
    let error = failure(&client);
    assert!(
        error.said().unwrap().contains("Permission denied"),
        "{error:?}"
    );
}

#[test]
#[ignore = "needs rex and sshd"]
fn says_when_rex_is_absent_or_must_not_start() {
    let host = Host::with(None, "REX_AUTOSTART=0");
    let client = Client::start(host.options("ssh://studio"));
    let_in(&client);
    assert_eq!(failure(&client), Error::NoRex);
    // Installed since: `ssh` has nothing more to ask.
    host.program("bin/rex", REX);
    client.rex.retry_now();
    client.wait("the other failure", |state| {
        state.connection == ConnectionState::Failed(Error::NoAutostart)
    });
    assert!(host.rex_server("start"));
    client.rex.retry_now();
    client.wait("the connection", State::is_connected);
}

#[test]
#[ignore = "needs rex and sshd"]
fn a_given_socket_needs_no_rex_command_there() {
    let host = Host::start(None);
    let mut far = Server::prepare(&[]);
    far.run();
    let address = format!("ssh://127.0.0.1:{}{}", host.port, far.socket().display());
    let client = Client::start(host.options(&address));
    let_in(&client);
    client.wait("the connection", State::is_connected);
}

#[test]
#[ignore = "needs rex"]
fn what_ssh_prints_is_shown_while_it_waits() {
    let host = Host::start(None);
    host.program("ssh", "echo 'visit https://login.example/a' >&2; sleep 60");
    let client = Client::start(host.options("ssh://studio"));
    client.wait("the text", |state| state.way.said.contains("login.example"));
    assert_eq!(client.rex.state().connection, ConnectionState::Connecting);
    // It can be closed while it waits, and does not take the time of the program.
    let start = Instant::now();
    client.rex.close();
    assert!(start.elapsed() < Duration::from_secs(2));
}

#[test]
#[ignore = "needs rex and sshd"]
fn the_path_that_the_other_computer_gives_reads_nothing_here() {
    // `ssh` puts variables of this computer in the paths that it carries.
    let status = r#"echo '{"endpoint":"unix://FOLDER/run/${DINOREX_TEST_VALUE}"}'"#;
    let host = Host::start(None);
    let folder = host.folder().display().to_string();
    host.program("bin/rex", &status.replace("FOLDER", &folder));
    host.program(
        "ssh",
        &format!("DINOREX_TEST_VALUE=made-up exec /usr/bin/ssh -F {folder}/ssh_config \"$@\""),
    );
    let told = UnixListener::bind(host.folder().join("run/made-up")).unwrap();
    told.set_nonblocking(true).unwrap();
    let client = Client::start(host.options("ssh://studio"));
    let_in(&client);
    client.wait("the refusal", |state| {
        matches!(state.connection, ConnectionState::Reconnecting { .. })
    });
    sleep(Duration::from_millis(500));
    assert!(told.accept().is_err(), "the value left this computer");
}

#[test]
#[ignore = "needs rex and sshd"]
fn closing_leaves_no_ssh_behind_when_the_host_hangs() {
    let host = Host::start(Some(REX));
    let folder = host.folder().display().to_string();
    // The one that stays keeps its number: the others only talk to it.
    host.program(
        "ssh",
        &format!(
            "case \"$*\" in *ControlMaster=yes*) echo $$ >{folder}/pid;; esac\n\
             exec /usr/bin/ssh -F {folder}/ssh_config \"$@\""
        ),
    );
    let client = Client::start(host.options("ssh://studio"));
    let_in(&client);
    client.wait("the connection", State::is_connected);
    let pid = std::fs::read_to_string(host.folder().join("pid")).unwrap();
    let process = Path::new("/proc").join(pid.trim());
    assert!(process.exists());

    let sshd = host.sessions();
    signal(&sshd, "-STOP");
    let start = Instant::now();
    client.rex.close();
    let took = start.elapsed();
    let end = Instant::now() + Duration::from_secs(1);
    while process.exists() && Instant::now() < end {
        sleep(Duration::from_millis(10));
    }
    let is_left = process.exists();
    signal(&sshd, "-CONT");
    assert!(took < Duration::from_secs(1), "{took:?}");
    assert!(!is_left, "ssh is still there");
}

fn signal(processes: &[String], name: &str) {
    let done = Command::new("kill").arg(name).args(processes).status();
    assert!(done.unwrap().success());
}
