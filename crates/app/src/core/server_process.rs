//! The process of the Rex server of this computer: how it was started, to start it again the same
//! way.

use std::collections::BTreeSet;
use std::path::Path;

/// What `rex server start` gives to the server that it leaves running on its own. The one of
/// systemd, or one in a terminal, does not have it: whoever started it must start it again.
const LEFT_RUNNING: &str = "REX_SERVER_LOG_PATH";

/// The variables that `rex server start` makes itself.
const OF_THE_COMMAND: [&str; 5] = [
    LEFT_RUNNING,
    "REX_SERVER",
    "REX_SERVER_START_DEADLINE",
    "REX_SERVER_START_LOCK_FD",
    "REX_SERVER_READY_FD",
];

pub struct Process {
    pub arguments: Vec<String>,
    /// Each one as `NAME=value`.
    pub environment: Vec<String>,
    /// It is in a service of systemd, and dinorex is not in the same one.
    pub is_of_service: bool,
}

impl Process {
    pub fn read(pid: u32) -> Option<Self> {
        let text = |file: &str| {
            let text = std::fs::read(format!("/proc/{file}")).ok()?;
            String::from_utf8(text).ok()
        };
        let lines = |file: &str| {
            let text = text(&format!("{pid}/{file}"))?;
            Some(text.split_terminator('\0').map(str::to_owned).collect())
        };
        let (its, ours) = (text(&format!("{pid}/cgroup"))?, text("self/cgroup")?);
        Some(Self {
            arguments: lines("cmdline")?,
            environment: lines("environ")?,
            is_of_service: is_of_another_service(&its, &ours),
        })
    }

    /// The options that the server was started with, but for the socket. `None` when it was not
    /// started by `rex server start` for this socket only.
    pub fn options(&self, socket: &Path) -> Option<Vec<String>> {
        let address = format!("unix://{}", socket.display());
        let [_, server, run, listen, at, options @ ..] = &self.arguments[..] else {
            return None;
        };
        let is_ours = [server, run, listen, at] == ["server", "run", "--listen", &address];
        let mut names = options.iter().filter(|option| option.starts_with("--"));
        let listens_elsewhere = names.any(|name| name.contains("listen"));
        let mut environment = self.environment.iter().filter_map(|it| it.split_once('='));
        let was_left_running = environment.any(|(name, _)| name == LEFT_RUNNING);
        (is_ours && !listens_elsewhere && was_left_running && !self.is_of_service)
            .then(|| options.to_vec())
    }

    /// Whether a server that dinorex starts finds the same configuration, state and programs.
    pub fn starts_alike(&self, ours: &[String]) -> bool {
        that_count(&self.environment) == that_count(ours)
    }
}

/// The variables of this process.
pub fn environment() -> Vec<String> {
    let variables = std::env::vars_os().map(|(name, value)| {
        let (name, value) = (name.to_string_lossy(), value.to_string_lossy());
        format!("{name}={value}")
    });
    variables.collect()
}

fn that_count(environment: &[String]) -> BTreeSet<&str> {
    let counts = |variable: &&str| {
        let name = variable.split('=').next().unwrap_or_default();
        let is_folder = name.starts_with("XDG_")
            && (name.ends_with("_HOME") || name.ends_with("_DIRS") || name.ends_with("_DIR"));
        let is_of_rex = name.starts_with("REX_") && !OF_THE_COMMAND.contains(&name);
        is_folder || is_of_rex || ["PATH", "HOME"].contains(&name)
    };
    let variables = environment.iter().map(String::as_str);
    variables.filter(counts).collect()
}

/// `its` and `ours`: what `/proc/PID/cgroup` says.
fn is_of_another_service(its: &str, ours: &str) -> bool {
    // An app of the desktop is in a scope. The services around it are the ones of the session.
    let unit = |cgroup: &str| {
        let parts = cgroup.trim().rsplit('/');
        let mut units = parts.filter(|part| part.ends_with(".service") || part.ends_with(".scope"));
        units.next().unwrap_or_default().to_owned()
    };
    let its = unit(its);
    its.ends_with(".service") && its != unit(ours)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOCKET: &str = "/run/rex.sock";

    fn process(line: &str) -> Process {
        Process {
            arguments: line.split(' ').map(str::to_owned).collect(),
            environment: vec!["REX_SERVER_LOG_PATH=/state/server.log".into()],
            is_of_service: false,
        }
    }

    #[test]
    fn only_a_server_that_a_command_started_here_is_known() {
        let known = |line| process(line).options(Path::new(SOCKET)).is_some();
        assert!(known("rex server run --listen unix:///run/rex.sock"));
        assert!(known(
            "rex server run --listen unix:///run/rex.sock --state-dir /listen"
        ));
        for line in [
            "rex server run --log-format text",
            "rex server run --listen unix:///run/other.sock",
            "rex server run --listen unix:///run/rex.sock --listen http://127.0.0.1:1",
            "rex server run --listen unix:///run/rex.sock --extra-listen=http://127.0.0.1:1",
            "other",
        ] {
            assert!(!known(line), "{line}");
        }
        let one = || process("rex server run --listen unix:///run/rex.sock");
        let in_a_terminal = Process {
            environment: Vec::new(),
            ..one()
        };
        assert_eq!(in_a_terminal.options(Path::new(SOCKET)), None);
        let of_service = Process {
            is_of_service: true,
            ..one()
        };
        assert_eq!(of_service.options(Path::new(SOCKET)), None);
    }

    #[test]
    fn the_folders_and_the_programs_must_be_the_same() {
        let variables = |text: &str| -> Vec<String> { text.split(' ').map(Into::into).collect() };
        let server = Process {
            environment: variables("HOME=/h PATH=/bin REX_SERVER=a REX_SERVER_READY_FD=4 TERM=x"),
            ..process("rex")
        };
        let alike = |ours| server.starts_alike(&variables(ours));
        assert!(alike("PATH=/bin HOME=/h XDG_ACTIVATION_TOKEN=1 TERM=y"));
        for other in [
            "HOME=/h",
            "HOME=/h PATH=/bin:/other",
            "HOME=/h PATH=/bin XDG_CONFIG_HOME=/c",
            "HOME=/h PATH=/bin XDG_RUNTIME_DIR=/r",
            "HOME=/h PATH=/bin REX_CONFIG=/c",
        ] {
            assert!(!alike(other), "{other}");
        }
    }

    #[test]
    fn a_unit_of_systemd_has_its_server() {
        const USER: &str = "0::/user.slice/user-1000.slice/user@1000.service/app.slice";
        let at = |unit: &str| format!("{USER}/{unit}\n");
        let ours = at("app-dinorex-7.scope");
        let is_another = |its: &str| is_of_another_service(its, &ours);
        assert!(is_another(&at("rex.service")));
        assert!(is_another("0::/system.slice/rex.service/server\n"));
        assert!(!is_another(&at("app-terminal-9.scope")));
        assert!(!is_another("0::/user.slice/session-2.scope\n"));
        // Both were started by the same one.
        assert!(!is_of_another_service(
            &at("desktop.service"),
            &at("desktop.service")
        ));
    }
}
