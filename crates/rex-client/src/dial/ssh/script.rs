//! What runs on the other computer, in its `sh`: it looks for the Rex server of the account, and
//! starts it when it does not run.
//!
//! No text of ours is in it: `ssh` gives it to `sh` as its input. Then each empty line asks it to
//! look again. It ends with its input, so with this program.

use serde::Deserialize;

use crate::address::is_plain_path;

/// The places inside the app of a Mac are a guess.
pub(super) const FIND_REX: &str = r#"
PATH="$PATH:$HOME/.local/bin"
for app in "$HOME/Applications/Rex.app" /Applications/Rex.app; do
  PATH="$PATH:$app/Contents/Resources/bin:$app/Contents/Resources:$app/Contents/Helpers"
done
status() { rex --autostart=false server status --json 2>/dev/null </dev/null | tr -d '\n'; }
look() {
  if ! command -v rex >/dev/null 2>&1; then echo 'dinorex: no rex'; return; fi
  found=$(status)
  if [ -z "$found" ]; then
    if [ "$REX_AUTOSTART" = 0 ]; then echo 'dinorex: no autostart'; return; fi
    rex server start >/dev/null </dev/null
    found=$(status)
  fi
  echo "dinorex: server $found"
}
echo 'dinorex: in'
look
while read -r again; do look; done
"#;

/// For a socket that the user gave: only keeps the connection.
pub(super) const STAY: &str = "
echo 'dinorex: in'
echo 'dinorex: ready'
while read -r again; do echo 'dinorex: ready'; done
";

/// What the script says. Other lines come from the settings of the account.
#[derive(Debug, PartialEq)]
pub(super) enum Said {
    /// The user is in: what comes now takes no time of theirs.
    In,
    NoRex,
    NoAutostart,
    /// The socket of the server. `None` when it did not start.
    Server(Option<String>),
    Ready,
}

pub(super) fn read(line: &str) -> Option<Said> {
    let said = line.trim_end().strip_prefix("dinorex: ")?;
    Some(match said {
        "in" => Said::In,
        "no rex" => Said::NoRex,
        "no autostart" => Said::NoAutostart,
        "ready" => Said::Ready,
        _ => Said::Server(socket(said.strip_prefix("server")?)),
    })
}

/// The socket in the answer of `rex server status --json`.
pub(in crate::dial) fn socket(status: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Status {
        endpoint: String,
        #[serde(default)]
        listeners: Vec<Listener>,
    }
    #[derive(Deserialize)]
    struct Listener {
        endpoint: String,
    }
    let status: Status = serde_json::from_str(status).ok()?;
    let listeners = status.listeners.into_iter().map(|one| one.endpoint);
    std::iter::once(status.endpoint)
        .chain(listeners)
        .find_map(|endpoint| Some(endpoint.strip_prefix("unix://")?.to_owned()))
        .filter(|path| is_plain_path(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_script_among_other_lines() {
        assert_eq!(read("Welcome to Ubuntu\n"), None);
        assert_eq!(read("dinorex: in\r\n"), Some(Said::In));
        assert_eq!(read("dinorex: no rex\n"), Some(Said::NoRex));
        assert_eq!(read("dinorex: server \n"), Some(Said::Server(None)));
        assert_eq!(read("dinorex: something new\n"), None);
    }

    #[test]
    fn finds_the_socket_of_the_server() {
        let found = |status: &str| read(&format!("dinorex: server {status}\n"));
        let path = |path: &str| Some(Said::Server(Some(path.into())));
        assert_eq!(
            found(r#"{"endpoint":"unix:///run/a b.sock"}"#),
            path("/run/a b.sock")
        );
        let web =
            r#"{"endpoint":"http://0.0.0.0:7297","listeners":[{"endpoint":"unix:///b.sock"}]}"#;
        assert_eq!(found(web), path("/b.sock"));
        for bad in [r"a\n", "a${HOME}", "%d", "a:b", "$(id)", r"a\\b"] {
            let bad = format!(r#"{{"endpoint":"unix:///{bad}"}}"#);
            assert_eq!(found(&bad), Some(Said::Server(None)), "{bad}");
        }
    }
}
