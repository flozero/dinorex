//! A newer `rex` is installed than the server that runs, and nobody uses that server: it starts
//! again by itself when dinorex opens, before the first session.
//!
//! A wrong restart loses work. So any answer that is missing or unclear means no, and the server
//! has the last word: it stops only if it has no session and no other client, in one step.

use super::server_process::{self, Process};
use super::{Core, ServerStart, origins, server};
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
    /// The variables of dinorex, that the next server gets.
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
        let is_alike = self.process.starts_alike(&self.environment);
        (is_idle && !self.status.exit_empty && can_look && is_alike)
            .then(|| self.process.options(socket))
            .flatten()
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
        environment: server_process::environment(),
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
            // It fails only when the app is closing.
            let _ = core.update(cx, |core, cx| {
                let allowed = origins::allowed(Settings::get(cx));
                let found = found.filter(|(_, options)| {
                    // Someone else may need the ones that are not in the list. The page of the
                    // settings offers to replace them.
                    let others = origins::missing(&origins::of(options), &allowed);
                    others.is_empty() && core.leaves_it_idle(cx)
                });
                let Some((pid, options)) = found else {
                    core.idle_restart = IdleRestart::Over;
                    return cx.notify();
                };
                let options = origins::with(&options, &allowed);
                let stop = core.rex.call("server.stop", json!({"if_idle": true}));
                let restart = move |socket: &Path| match stop.wait() {
                    // Without an answer, it may have stopped.
                    Ok(_) | Err(Error::ConnectionLost | Error::Timeout { .. }) => {
                        server::start_after(pid, socket, &options)
                    }
                    // Someone uses it now.
                    Err(_) => Ok(None),
                };
                core.run_server(ServerStart::Restarting, restart, cx);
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
            environment: arguments("REX_SERVER_LOG_PATH=/state/server.log HOME=/home"),
            is_of_service: false,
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
            environment: arguments("HOME=/home"),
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
    fn other_variables_leave_it_alone() {
        let mut other = facts(json!({}));
        other.environment = arguments("HOME=/home XDG_CONFIG_HOME=/other");
        assert_eq!(options(&other), None);
    }

    #[test]
    fn a_missing_answer_is_no_answer() {
        let status = json!({"pid": 7, "session_count": 0});
        assert!(serde_json::from_value::<Status>(status).is_err());
    }
}
