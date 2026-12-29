//! The Rex server of this machine: how it is, and what can be done with it.

use super::compatibility::{Version, words};
use super::files::{copy_debug_info, open_file, short};
use super::route::Route;
use super::screen::row_button;
use crate::actions;
use crate::core::Core;
use crate::keymap;
use crate::workspace::Workspace;
use dinorex_ui::controls::{button, card, card_section, setting_row};
use dinorex_ui::{PillKind, TextRole, Theme, Typography};
use gpui::{
    AnyElement, AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, Task,
    WeakEntity, Window, div, px,
};
use rex_client::{API_REVISION, Address, Reply};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// What the server says of itself. An older one can leave some of it out.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Status {
    pid: Option<u32>,
    /// As RFC 3339.
    started_at: Option<String>,
    log_path: Option<PathBuf>,
}

pub struct ServerPage {
    workspace: WeakEntity<Workspace>,
    core: Entity<Core>,
    status: Status,
    version: Version,
    /// The one of the `rex` command, when the server is on this computer.
    installed: Option<Version>,
    /// The connection that `status` is from.
    instance: Option<String>,
    asking: Vec<Task<()>>,
}

impl ServerPage {
    pub fn new(
        workspace: WeakEntity<Workspace>,
        core: Entity<Core>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&core, |this, core, cx| {
            let instance = instance(core.read(cx));
            if this.instance != instance {
                this.ask(cx);
            }
            cx.notify();
        })
        .detach();
        Self {
            workspace,
            core,
            status: Status::default(),
            version: Version::default(),
            installed: None,
            instance: None,
            asking: Vec::new(),
        }
    }

    /// Asks the server how it is.
    pub fn ask(&mut self, cx: &mut Context<Self>) {
        let core = self.core.read(cx);
        self.instance = instance(core);
        if self.instance.is_none() {
            return;
        }
        let (status, version) = (
            core.rex().call("server.status", json!({})),
            core.rex().call("server.version", json!({})),
        );
        let is_here = core.is_same_computer();
        let installed =
            cx.background_spawn(async move { is_here.then(Version::installed).flatten() });
        // Each one shows as soon as it is there: the command can take long.
        self.asking = vec![
            self.show(answer(status), |this, status| this.status = status, cx),
            self.show(answer(version), |this, version| this.version = version, cx),
            self.show(installed, |this, installed| this.installed = installed, cx),
        ];
    }

    fn show<T: 'static>(
        &self,
        answer: impl Future<Output = T> + 'static,
        put: fn(&mut Self, T),
        cx: &mut Context<Self>,
    ) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            // It fails when the window has closed.
            let _ = this.update(cx, |this, cx| {
                put(this, answer);
                cx.notify();
            });
        })
    }

    /// These actions ask their own question.
    fn run(&self, action: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            // It fails when the window has closed.
            let _ = workspace.update(cx, |workspace, cx| {
                actions::perform(workspace, &action.into(), window, cx)
            });
        });
    }

    fn state(&self, cx: &mut Context<Self>) -> AnyElement {
        let core = self.core.read(cx);
        let is_connected = core.state().is_connected();
        let palette = &Theme::get(cx).palette;
        let (color, title) = match is_connected {
            true => (palette.success, "Connected"),
            false => (palette.danger, "Not connected"),
        };
        let started = self.status.started_at.as_deref().and_then(read_time);
        let age = started.and_then(|started| started.elapsed().ok());
        let about = match (is_connected, age) {
            (true, Some(age)) => format!("Running for {}", readable(age)),
            _ => String::new(),
        };
        let dot = div().size(px(9.)).rounded(px(4.5)).bg(color);
        let restart = match is_connected {
            true => "Restart…",
            false => "Start",
        };
        let restart = button("restart", restart, PillKind::Quiet).on_click(cx.listener(
            move |this, _, window, cx| {
                let core = this.core.clone();
                if !is_connected {
                    return core.update(cx, |core, cx| core.start_server(cx));
                }
                this.run("client.server.restart", window, cx);
            },
        ));
        let stop = button("stop", "Stop…", PillKind::Quiet).on_click(
            cx.listener(|this, _, window, cx| this.run("dinorex.server.stop", window, cx)),
        );
        let row = setting_row(title).about(about).control(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(dot)
                .children(is_connected.then_some(stop))
                .child(restart),
        );
        let mut card = card().child(row);
        let value = |title: &'static str, value: String| {
            let quiet = Theme::get(cx).surfaces.text_secondary;
            setting_row(title).control(
                div()
                    .max_w(px(300.))
                    .truncate()
                    .text_role(TextRole::Row)
                    .text_color(quiet)
                    .child(value),
            )
        };
        if is_connected {
            let version = self.version.version.clone();
            card = card.children(version.map(|version| value("Version", version)));
            let theirs = core.state().server.as_ref().map(|it| it.api_revision);
            card = card.children(theirs.map(|theirs| {
                let installed = self.installed.as_ref();
                let about = words(API_REVISION, theirs, &self.version, installed);
                setting_row("Compatibility").about(about)
            }));
            card = card.child(value("Sessions", core.state().sessions.len().to_string()));
            let pid = self.status.pid;
            card = card.children(pid.map(|pid| value("Process", pid.to_string())));
        }
        card = card.child(match core.address() {
            Address::Socket(socket) => value("Socket", short(socket)),
            address => value("Address", address.to_string()),
        });
        card_section("Rex server", card).into_any_element()
    }

    fn files(&self, cx: &mut Context<Self>) -> AnyElement {
        let open_row = |title: &'static str, id: &'static str, file: &Path, open: PathBuf| {
            setting_row(title)
                .about(short(file))
                .control(row_button(id, "Open", move |_, cx| open_file(&open, cx)))
        };
        let log = self.status.log_path.as_deref();
        // On another computer, or somewhere else after another kind of start, such as systemd.
        let is_here = self.core.read(cx).is_same_computer();
        let log = log.filter(|log| is_here && log.is_file());
        let logs = log.and_then(|log| Some(open_row("Logs", "logs", log, log.parent()?.into())));
        let config = keymap::get(cx).config_here(cx);
        let config = config.map(|file| open_row("Config file", "config", &file, file.clone()));
        let debug = setting_row("Debug info")
            .about("Versions and changed settings, without names of sessions or folders.")
            .control(row_button("debug", "Copy", copy_debug_info));
        let workspace = self.workspace.clone();
        let live = setting_row("Live figures")
            .about("The processor, the graphics card, the network and the Rex API.")
            .on_open(move |_, window, cx| {
                // It fails when the window has closed.
                let _ = workspace.update(cx, |workspace, cx| {
                    workspace.open_settings(Route::named("diagnostics"), window, cx)
                });
            });
        let card = card()
            .child(live)
            .children(logs)
            .children(config)
            .child(debug);
        card_section("Diagnostics", card).into_any_element()
    }

    /// What the server says is wrong in `init.lua` and in the shortcuts.
    fn mistakes(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let mistakes = keymap::get(cx).diagnostics();
        let rows = mistakes
            .into_iter()
            .map(|mistake| setting_row(mistake.message).about(mistake.source));
        let rows: Vec<_> = rows.collect();
        let has_some = !rows.is_empty();
        has_some.then(|| card_section("Mistakes", card().children(rows)).into_any_element())
    }
}

impl Render for ServerPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(22.))
            .child(self.state(cx))
            .child(self.files(cx))
            .children(self.mistakes(cx))
    }
}

fn instance(core: &Core) -> Option<String> {
    let state = core.state();
    let server = state.server.as_ref().filter(|_| state.is_connected())?;
    Some(server.instance_id.to_string())
}

/// Nothing when the server does not know the question: its line is left out.
async fn answer<T: Default + for<'a> Deserialize<'a>>(reply: Reply<Value>) -> T {
    let answer = reply.await.ok();
    let answer = answer.and_then(|answer| serde_json::from_value(answer).ok());
    answer.unwrap_or_default()
}

/// From `2026-12-29T17:42:59.95Z`: the server always writes the time of Greenwich.
fn read_time(text: &str) -> Option<SystemTime> {
    let (date, time) = text.strip_suffix('Z')?.split_once('T')?;
    let numbers = |text: &str, sign: char| {
        let parts = text.split(sign).map(|part| part.parse::<f64>().ok());
        parts.collect::<Option<Vec<_>>>()
    };
    let (date, time) = (numbers(date, '-')?, numbers(time, ':')?);
    let ([year, month, day], [hours, minutes, seconds]) = (&date[..], &time[..]) else {
        return None;
    };
    // Years that begin in March have their leap day at the end.
    let year = if *month <= 2. { year - 1. } else { *year };
    let months = (month + 9.) % 12.;
    let leaps = (year / 4.).floor() - (year / 100.).floor() + (year / 400.).floor();
    let days = year * 365. + leaps + ((months * 153. + 2.) / 5.).floor() + day - 1. - 719_468.;
    let since = ((days * 24. + hours) * 60. + minutes) * 60. + seconds;
    let since = Duration::try_from_secs_f64(since).ok()?;
    Some(SystemTime::UNIX_EPOCH + since)
}

/// `2 h 5 min`: the two largest parts.
fn readable(age: Duration) -> String {
    let minutes = age.as_secs() / 60;
    let (days, hours, minutes) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    match (days, hours, minutes) {
        (0, 0, 0) => "less than a minute".to_owned(),
        (0, 0, minutes) => format!("{minutes} min"),
        (0, hours, minutes) => format!("{hours} h {minutes} min"),
        (days, hours, _) => format!("{days} d {hours} h"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_of_the_server_is_read() {
        let seconds = |text| {
            let time = read_time(text)?;
            let since = time.duration_since(SystemTime::UNIX_EPOCH).ok()?;
            Some(since.as_secs())
        };
        assert_eq!(seconds("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(seconds("2000-02-29T12:00:00Z"), Some(951_825_600));
        assert_eq!(
            seconds("2026-12-29T17:42:59.95193073Z"),
            Some(1_798_566_179)
        );
        assert_eq!(seconds("yesterday"), None);
    }

    #[test]
    fn an_age_has_two_parts() {
        let age = |minutes: u64| readable(Duration::from_secs(minutes * 60));
        assert_eq!(age(0), "less than a minute");
        assert_eq!(age(125), "2 h 5 min");
        assert_eq!(age(60 * 49), "2 d 1 h");
    }
}
