//! A newer `rex` is installed than the server that runs, and nobody uses that server: it starts
//! again by itself when dinorex opens, before the first session.
//!
//! A wrong restart loses work. So any answer that is missing or unclear means no, and the server
//! has the last word: it stops only if it has no session and no other client, in one step.

use super::{Core, ServerStart, server};
use crate::files;
use crate::hosts::HERE;
use crate::settings::compatibility::Version;
use crate::tunnels;
use dinorex_ui::Settings;
use futures::FutureExt;
use gpui::{App, Context, Task};
use rex_client::{Address, ClientId, Error, Reply, Rex};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;

/// The first session waits for the answers, so not for long.
const LIMIT: Duration = Duration::from_secs(3);

/// Once per launch: a version that stays the same must not make a loop.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum IdleRestart {
    #[default]
    NotAsked,
    Asking,
    Over,
}

/// What decides, in the words of the server.
struct Facts {
    status: Status,
    clients: Clients,
    help: Help,
    process: Process,
}

/// The process of the server.
struct Process {
    arguments: Vec<String>,
    environment: Vec<String>,
}

#[derive(Deserialize)]
struct Status {
    pid: u32,
    session_count: u32,
    /// It ends by itself once nobody uses it.
    exit_empty: bool,
    tailscale: Tailscale,
    pairing: Pairing,
}

#[derive(Deserialize)]
struct Tailscale {
    state: String,
}

#[derive(Deserialize)]
struct Pairing {
    /// Until when a new device can ask.
    open_until: Option<String>,
    request: Option<Value>,
    devices: Option<Vec<Device>>,
}

#[derive(Deserialize)]
struct Device {
    connected: bool,
}

#[derive(Deserialize)]
struct Clients {
    clients: Vec<Client>,
}

#[derive(Deserialize)]
struct Client {
    client_id: ClientId,
}

#[derive(Deserialize)]
struct Help {
    methods: Vec<Method>,
}

#[derive(Deserialize)]
struct Method {
    name: String,
    #[serde(default)]
    input_schema: Value,
}

impl Facts {
    /// How to start the server again as it is. `None`: leave it alone.
    fn options(&self, socket: &Path, me: &ClientId) -> Option<Vec<String>> {
        let Status {
            tailscale, pairing, ..
        } = &self.status;
        let is_alone = matches!(&self.clients.clients[..], [only] if only.client_id == *me);
        let mut devices = pairing.devices.iter().flatten();
        let is_pairing = pairing.open_until.is_some() || pairing.request.is_some();
        let is_idle = self.status.session_count == 0
            && is_alone
            && !is_pairing
            && !devices.any(|device| device.connected)
            && tailscale.state == "disabled";
        // An older server could stop without looking.
        let mut methods = self.help.methods.iter();
        let stop = methods.find(|method| method.name == "server.stop")?;
        let can_look = stop.input_schema.pointer("/properties/if_idle").is_some();
        (is_idle && !self.status.exit_empty && can_look)
            .then(|| self.process.options(socket))
            .flatten()
    }
}

/// What `rex server start` gives to the server that it leaves running on its own. The one of
/// systemd, or one in a terminal, does not have it: whoever started it must start it again.
const LEFT_RUNNING: &str = "REX_SERVER_LOG_PATH=";

impl Process {
    fn read(pid: u32) -> Option<Self> {
        let lines = |file: &str| {
            let text = std::fs::read(format!("/proc/{pid}/{file}")).ok()?;
            let text = String::from_utf8(text).ok()?;
            Some(text.split_terminator('\0').map(str::to_owned).collect())
        };
        Some(Self {
            arguments: lines("cmdline")?,
            environment: lines("environ")?,
        })
    }

    /// The options that the server was started with, but for the socket. `None` when it was not
    /// started by `rex server start` for this socket only.
    fn options(&self, socket: &Path) -> Option<Vec<String>> {
        let address = format!("unix://{}", socket.display());
        let [_, server, run, listen, at, options @ ..] = &self.arguments[..] else {
            return None;
        };
        let is_ours = [server, run, listen, at] == ["server", "run", "--listen", &address];
        let listens_elsewhere = options.iter().any(|option| option.contains("listen"));
        let mut environment = self.environment.iter();
        let was_left_running = environment.any(|variable| variable.starts_with(LEFT_RUNNING));
        (is_ours && !listens_elsewhere && was_left_running).then(|| options.to_vec())
    }
}

async fn answer<T: for<'a> Deserialize<'a>>(reply: Reply<Value>) -> Option<T> {
    serde_json::from_value(reply.await.ok()?).ok()
}

async fn is_outdated(rex: &Rex, installed: Task<Option<Version>>) -> Option<bool> {
    let running: Version = answer(rex.call("server.version", json!({}))).await?;
    Some(installed.await?.is_newer_than(&running))
}

async fn facts(rex: &Rex) -> Option<Facts> {
    let status: Status = answer(rex.call("server.status", json!({}))).await?;
    Some(Facts {
        clients: answer(rex.call("client.list", json!({}))).await?,
        help: answer(rex.call("help.all", json!({}))).await?,
        process: Process::read(status.pid)?,
        status,
    })
}

impl Core {
    /// Whether sessions can be made without being asked: not while the server may start again.
    pub fn is_ready(&self) -> bool {
        self.state.is_connected() && self.idle_restart != IdleRestart::Asking
    }

    /// Nothing on this side needs the server, now.
    fn leaves_it_idle(&self, cx: &App) -> bool {
        Settings::get(cx).restarts_idle_server
            && self.host == HERE
            && self.same_computer
            && self.state.is_connected()
            && self.state.sessions.is_empty()
            && files::copies(cx).read(cx).running().is_empty()
            && tunnels::shared(cx).read(cx).is_empty()
    }

    /// At the first connection of this launch only.
    pub(super) fn restart_if_idle(&mut self, cx: &mut Context<Self>) {
        if self.idle_restart != IdleRestart::NotAsked || !self.state.is_connected() {
            return;
        }
        self.idle_restart = IdleRestart::Over;
        let Address::Socket(socket) = self.address.clone() else {
            return;
        };
        let me = self.state.server.as_ref().map(|it| it.client_id.clone());
        let Some(me) = me.filter(|_| self.leaves_it_idle(cx)) else {
            return;
        };
        self.idle_restart = IdleRestart::Asking;
        let (rex, installed) = (self.rex.clone(), Version::of_the_command(cx));
        let options = async move {
            if !is_outdated(&rex, installed).await? {
                return None;
            }
            let facts = facts(&rex).await?;
            Some((facts.status.pid, facts.options(&socket, &me)?))
        };
        let limit = cx.background_executor().timer(LIMIT);
        cx.spawn(async move |core, cx| {
            let found = futures::select_biased! {
                found = options.boxed_local().fuse() => found,
                _ = limit.fuse() => None,
            };
            let stop = core.update(cx, |core, cx| {
                let found = found.filter(|_| core.leaves_it_idle(cx))?;
                let idle = json!({"if_idle": true});
                Some((found, core.rex.call("server.stop", idle)))
            });
            let stopped = match stop {
                Ok(Some((found, reply))) => match reply.await {
                    Ok(_) => Some(found),
                    // It may have stopped. To start one that still runs changes nothing.
                    Err(Error::ConnectionLost | Error::Timeout { .. }) => Some(found),
                    Err(_) => None,
                },
                _ => None,
            };
            // It fails only when the app is closing.
            let _ = core.update(cx, |core, cx| {
                let Some((pid, options)) = stopped else {
                    core.idle_restart = IdleRestart::Over;
                    return cx.notify();
                };
                let start = move |socket: &Path| server::start_after(pid, socket, &options);
                core.run_server(ServerStart::Restarting, start, cx);
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOCKET: &str = "/run/rex.sock";

    fn arguments(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_owned).collect()
    }

    fn process(line: &str) -> Process {
        Process {
            arguments: arguments(line),
            environment: vec!["REX_SERVER_LOG_PATH=/state/server.log".into()],
        }
    }

    fn me() -> ClientId {
        ClientId::new("client:me")
    }

    /// A server that can start again, with these fields of its status changed.
    fn facts(change: Value) -> Facts {
        let mut status = json!({
            "pid": 7,
            "session_count": 0,
            "exit_empty": false,
            "tailscale": {"state": "disabled"},
            "pairing": {"state": "off"},
        });
        for (name, value) in change.as_object().unwrap() {
            status[name] = value.clone();
        }
        let schema = json!({"properties": {"if_idle": {"type": "boolean"}}});
        Facts {
            status: serde_json::from_value(status).unwrap(),
            clients: serde_json::from_value(json!({"clients": [{"client_id": me()}]})).unwrap(),
            help: Help {
                methods: vec![Method {
                    name: "server.stop".into(),
                    input_schema: schema,
                }],
            },
            process: process("rex server run --listen unix:///run/rex.sock --max-sessions 9"),
        }
    }

    fn options(facts: &Facts) -> Option<Vec<String>> {
        facts.options(Path::new(SOCKET), &me())
    }

    #[test]
    fn an_idle_server_keeps_its_options() {
        let kept = options(&facts(json!({})));
        assert_eq!(kept, Some(arguments("--max-sessions 9")));
        let away = json!({"pairing": {"devices": [{"connected": false}]}});
        assert!(options(&facts(away)).is_some());
    }

    #[test]
    fn a_server_in_use_is_left_alone() {
        let used = [
            json!({"session_count": 1}),
            json!({"exit_empty": true}),
            json!({"tailscale": {"state": "running"}}),
            json!({"pairing": {"devices": [{"connected": true}]}}),
            json!({"pairing": {"open_until": "2026-12-29T00:00:00Z"}}),
            json!({"pairing": {"request": {"device_id": "a"}}}),
        ];
        for change in used {
            assert_eq!(options(&facts(change.clone())), None, "{change}");
        }
    }

    #[test]
    fn another_client_or_an_old_stop_leaves_it_alone() {
        let mut two = facts(json!({}));
        let other = ClientId::new("client:other");
        two.clients.clients.push(Client { client_id: other });
        assert_eq!(options(&two), None);

        let mut old = facts(json!({}));
        old.help.methods[0].input_schema = json!({"properties": {}});
        assert_eq!(options(&old), None);
        old.help.methods.clear();
        assert_eq!(options(&old), None);
    }

    #[test]
    fn only_a_server_that_a_command_started_here_is_known() {
        let known = |line| process(line).options(Path::new(SOCKET)).is_some();
        assert!(known("rex server run --listen unix:///run/rex.sock"));
        for line in [
            "rex server run --log-format text",
            "rex server run --listen unix:///run/other.sock",
            "rex server run --listen unix:///run/rex.sock --listen http://127.0.0.1:1",
            "rex server run --listen unix:///run/rex.sock --extra-listen=http://127.0.0.1:1",
            "other",
        ] {
            assert!(!known(line), "{line}");
        }
        let mut in_a_terminal = process("rex server run --listen unix:///run/rex.sock");
        in_a_terminal.environment.clear();
        assert_eq!(in_a_terminal.options(Path::new(SOCKET)), None);
    }

    #[test]
    fn a_missing_answer_is_no_answer() {
        let status = json!({"pid": 7, "session_count": 0});
        assert!(serde_json::from_value::<Status>(status).is_err());
    }
}
