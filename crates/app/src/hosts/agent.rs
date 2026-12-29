//! The program that holds the keys of `ssh`.

use dinorex_ui::Settings;
use dinorex_ui::settings::SshAgent;
use dinorex_ui::settings::files::folder;
use std::io::{self, Error, ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Its socket, where its own documentation says it is. `None`: `ssh` decides.
pub fn socket(settings: &Settings) -> Option<PathBuf> {
    let home = || std::env::home_dir();
    let runtime = || folder("XDG_RUNTIME_DIR", ".");
    match settings.ssh_agent {
        SshAgent::System => None,
        SshAgent::OnePassword => Some(home()?.join(".1password/agent.sock")),
        SshAgent::Bitwarden => Some(home()?.join(".bitwarden-ssh-agent.sock")),
        SshAgent::YubikeyAgent => Some(runtime()?.join("yubikey-agent/yubikey-agent.sock")),
        SshAgent::GpgAgent => Some(runtime()?.join("gnupg/S.gpg-agent.ssh")),
        SshAgent::Custom => {
            let path = settings.ssh_agent_socket.trim();
            let path = match (path.strip_prefix("~/"), home()) {
                (Some(rest), Some(home)) => home.join(rest),
                _ => PathBuf::from(path),
            };
            (!path.as_os_str().is_empty()).then_some(path)
        }
    }
}

/// How long an agent can take, for example to unlock.
const PATIENCE: Duration = Duration::from_secs(3);

/// The socket to ask for its state: the one above, else the one of the desktop.
pub fn socket_to_ask(settings: &Settings) -> Option<PathBuf> {
    // A test never speaks to the agent of who runs it.
    let of_desktop = || match cfg!(test) {
        true => None,
        false => std::env::var_os("SSH_AUTH_SOCK").map(PathBuf::from),
    };
    socket(settings).or_else(|| match settings.ssh_agent {
        SshAgent::System => of_desktop(),
        _ => None,
    })
}

/// How many keys an agent holds. It waits: call it from the background.
///
/// Nothing but the count is read: see draft-miller-ssh-agent, "Requesting a list of keys".
pub fn count_keys(socket: &Path) -> io::Result<u32> {
    const LIST_KEYS: u8 = 11;
    const KEYS: u8 = 12;
    let mut agent = UnixStream::connect(socket)?;
    agent.set_read_timeout(Some(PATIENCE))?;
    agent.set_write_timeout(Some(PATIENCE))?;
    agent.write_all(&[0, 0, 0, 1, LIST_KEYS])?;
    // The length, the kind of the answer, then the count.
    let mut answer = [0; 9];
    agent.read_exact(&mut answer[..5])?;
    if answer[4] != KEYS {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "it does not say its keys",
        ));
    }
    agent.read_exact(&mut answer[5..])?;
    Ok(u32::from_be_bytes([
        answer[5], answer[6], answer[7], answer[8],
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An agent of this test alone, ended with it.
    struct Agent {
        child: std::process::Child,
        folder: PathBuf,
    }

    impl Agent {
        fn start() -> Self {
            let folder = std::env::temp_dir().join(format!("dinorex-agent-{}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            let mut command = std::process::Command::new("ssh-agent");
            command.arg("-D").arg("-a").arg(folder.join("socket"));
            command.env_remove("SSH_AUTH_SOCK");
            let child = command.stdout(std::process::Stdio::null()).spawn().unwrap();
            let end = std::time::Instant::now() + Duration::from_secs(10);
            while count_keys(&folder.join("socket")).is_err() {
                assert!(std::time::Instant::now() < end, "the agent does not start");
                std::thread::sleep(Duration::from_millis(10));
            }
            Self { child, folder }
        }

        fn run(&self, program: &str, args: &[&str]) {
            let mut command = std::process::Command::new(program);
            command.args(args).current_dir(&self.folder);
            command.env("SSH_AUTH_SOCK", self.folder.join("socket"));
            let done = command.output().unwrap();
            assert!(done.status.success(), "{done:?}");
        }
    }

    impl Drop for Agent {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    #[test]
    fn an_agent_says_how_many_keys_it_has() {
        let agent = Agent::start();
        let socket = agent.folder.join("socket");
        assert_eq!(count_keys(&socket).unwrap(), 0);
        for name in ["one", "two"] {
            agent.run("ssh-keygen", &["-q", "-t", "ed25519", "-N", "", "-f", name]);
            agent.run("ssh-add", &["-q", name]);
        }
        assert_eq!(count_keys(&socket).unwrap(), 2);
        assert!(count_keys(&agent.folder.join("nobody")).is_err());
    }

    #[test]
    fn a_program_that_is_no_agent_is_not_believed() {
        let folder = std::env::temp_dir().join(format!("dinorex-no-agent-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let socket = folder.join("socket");
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let other = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(&[0, 0, 0, 1, 5]).unwrap();
            // Until the other side has read it.
            let _ = stream.read(&mut [0; 16]);
        });
        assert!(count_keys(&socket).is_err());
        other.join().unwrap();
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_socket_of_another_agent_is_the_one_of_the_user() {
        let mut settings = Settings::default();
        assert_eq!(socket(&settings), None);
        settings.ssh_agent = SshAgent::Custom;
        assert_eq!(socket(&settings), None);
        settings.ssh_agent_socket = " /run/keys.sock ".into();
        assert_eq!(socket(&settings), Some("/run/keys.sock".into()));
        settings.ssh_agent_socket = "~/keys.sock".into();
        let home = std::env::home_dir().unwrap();
        assert_eq!(socket(&settings), Some(home.join("keys.sock")));
    }
}
