//! What the window says when there is no tab to show, or no server.

use crate::core::{Core, ServerStart};
use crate::failure::sentence;
use crate::hosts::{self, HERE, HostId, HostStatus, Hosts};
use crate::workspace::Workspace;
use dinorex_ui::{
    Elevation, Icon, PillKind, TextRole, Theme, Typography, pill_button, popup, working,
};
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Entity, SharedString, Stateful, Window, div,
    prelude::*, px,
};
use rex_client::{ConnectionState, Error, State};

/// What there is to say about the server.
#[derive(Clone, Debug, PartialEq)]
enum Trouble {
    Connecting,
    Starting,
    Stopping,
    RestartAsked,
    NotRunning(Option<SharedString>),
    Unreachable(String),
    /// The server runs another version than the one we know.
    Outdated,
    /// Trying again by itself will not help.
    Refused(String),
}

fn trouble(state: &State, start: &ServerStart) -> Option<Trouble> {
    let error = match &state.connection {
        ConnectionState::Connected => return None,
        ConnectionState::Connecting | ConnectionState::Closed => return Some(Trouble::Connecting),
        ConnectionState::Failed(error) | ConnectionState::Reconnecting { error, .. } => error,
    };
    let trouble = match (error, start) {
        (_, ServerStart::Starting | ServerStart::Restarting) => Trouble::Starting,
        (_, ServerStart::Stopping) => Trouble::Stopping,
        (Error::ServerNotRunning, ServerStart::Failed(why)) => {
            Trouble::NotRunning(Some(why.clone()))
        }
        (Error::ServerNotRunning, _) => Trouble::NotRunning(None),
        (_, ServerStart::RestartAsked) => Trouble::RestartAsked,
        (_, ServerStart::Failed(why)) => Trouble::Unreachable(why.to_string()),
        (Error::Incompatible(_), _) => Trouble::Outdated,
        (Error::WrongUser, _) => Trouble::Refused(sentence(error)),
        // The server has just closed the connection: the next attempt tells more.
        (Error::ConnectionLost, _) => Trouble::Connecting,
        // The title already says that it cannot be reached.
        (Error::Unreachable(why), _) => Trouble::Unreachable(sentence(why)),
        (error, _) => Trouble::Unreachable(sentence(error)),
    };
    Some(trouble)
}

type OnClick = fn(&mut Core, &mut gpui::Context<Core>);

/// The buttons that can help, the main one first.
fn remedies(trouble: &Trouble) -> Vec<(&'static str, OnClick)> {
    let retry: OnClick = |core, _| core.rex().retry_now();
    let ask: OnClick = |core, cx| core.ask_restart(true, cx);
    match trouble {
        Trouble::Connecting | Trouble::Starting | Trouble::Stopping => vec![],
        Trouble::RestartAsked => vec![
            ("Restart Server", |core, cx| core.restart_server(cx)),
            ("Cancel", |core, cx| core.ask_restart(false, cx)),
        ],
        Trouble::NotRunning(_) => vec![
            ("Start Server", |core, cx| core.start_server(cx)),
            ("Try Again", retry),
        ],
        Trouble::Unreachable(_) | Trouble::Outdated => {
            vec![("Try Again", retry), ("Restart Server…", ask)]
        }
        Trouble::Refused(_) => vec![("Try Again", retry)],
    }
}

/// The same for the title in the pane and for the line over the tabs.
const OUTDATED: &str = "This Rex server needs another version of dinorex.";
const RESTART_ENDS: &str = "Every program running in your sessions will stop.";

/// Fills the pane when there is no tab.
pub fn empty_view(workspace: &Entity<Workspace>, cx: &App) -> AnyElement {
    let core = workspace.read(cx).core();
    let state = core.read(cx).state();
    if !state.is_connected() && !core.read(cx).is_down() {
        // It is most often there in a blink.
        return div().into_any_element();
    }
    if !state.is_connected() && *core.read(cx).host() != hosts::HERE {
        return remote_view(workspace, cx);
    }
    let Some(trouble) = trouble(state, core.read(cx).server_start()) else {
        let workspace = workspace.read(cx);
        let run = |label, action, kind| {
            button(label, kind, cx).on_click(move |_: &ClickEvent, window, cx| {
                crate::actions::dispatch(action, window, cx)
            })
        };
        let is_elsewhere = |tab| workspace.is_elsewhere(tab, cx);
        if workspace.tab_id().is_some_and(is_elsewhere) {
            let text = "Close that window to bring the tab back.";
            return message(Icon::Float, "Open in Another Window", text.into(), cx)
                .child(
                    buttons()
                        .child(run(
                            "Go to Window",
                            "dinorex.tab.go_to_window",
                            PillKind::Main,
                        ))
                        .child(run(
                            "Restore to This Window",
                            "dinorex.tab.restore",
                            PillKind::Quiet,
                        )),
                )
                .into_any_element();
        }
        let (title, text, label, action) = match workspace.session(cx) {
            Some(_) => (
                "No Tab",
                "This session is empty.",
                "New Tab",
                "client.tab.new",
            ),
            None => (
                "No Session",
                "Sessions keep your terminals running.",
                "New Session",
                "session.new",
            ),
        };
        return message(Icon::Terminal, title, text.into(), cx)
            .child(buttons().child(run(label, action, PillKind::Main)))
            .into_any_element();
    };
    let (icon, title, text): (_, _, SharedString) = match &trouble {
        Trouble::Connecting => (None, "Connecting…", "".into()),
        Trouble::Starting => (None, "Starting the Rex Server…", "".into()),
        Trouble::Stopping => (None, "Stopping the Rex Server…", "".into()),
        Trouble::NotRunning(why) => (
            Some(Icon::Plug),
            "The Rex Server Is Not Running",
            why.clone()
                .unwrap_or("Start it to open your sessions.".into()),
        ),
        Trouble::Unreachable(why) => (Some(Icon::Plug), "Cannot Reach the Rex Server", why.into()),
        Trouble::RestartAsked => (
            Some(Icon::Warning),
            "Restart the Rex Server?",
            RESTART_ENDS.into(),
        ),
        Trouble::Outdated => (
            Some(Icon::Warning),
            "Cannot Use This Rex Server",
            OUTDATED.into(),
        ),
        Trouble::Refused(why) => (
            Some(Icon::Warning),
            "Cannot Use This Rex Server",
            why.into(),
        ),
    };
    let view = match icon {
        Some(icon) => message(icon, title, text, cx),
        None => waiting(title, cx),
    };
    view.child(buttons().children(remedy_buttons(core, &trouble, cx)))
        .into_any_element()
}

/// What can be done about the remote host of this window while it is not connected. Going to
/// another computer is one of these: the window never does it by itself.
fn remote_buttons(
    workspace: &Entity<Workspace>,
    status: Option<&HostStatus>,
    cx: &App,
) -> Vec<Stateful<Div>> {
    let host = workspace.read(cx).host(cx).clone();
    let change = |label, change: fn(&mut Hosts, &HostId, &mut Context<Hosts>)| {
        let host = host.clone();
        button(label, PillKind::Main, cx).on_click(move |_, _, cx| {
            let hosts = hosts::shared(cx).clone();
            hosts.update(cx, |hosts, cx| change(hosts, &host, cx));
        })
    };
    let show = |label| {
        let host = host.clone();
        button(label, PillKind::Quiet, cx).on_click(move |_, _, cx| hosts::show(&host, cx))
    };
    let mut buttons = match status {
        Some(HostStatus::Disconnected | HostStatus::SameAs(_)) => {
            vec![change("Connect", Hosts::connect)]
        }
        Some(status) if status.can_retry() => {
            vec![change("Try Again", Hosts::retry), show("Details…")]
        }
        Some(HostStatus::Asks(_) | HostStatus::Doubt(_)) => vec![show("Answer…")],
        Some(HostStatus::Waits(_) | HostStatus::Failed(_)) => vec![show("Details…")],
        _ => vec![],
    };
    let is_off = matches!(
        status,
        None | Some(HostStatus::Disconnected | HostStatus::SameAs(_))
    );
    if is_off && workspace.read(cx).can_change_host() {
        let workspace = workspace.clone();
        let label = format!("Show {}", hosts::name_of(&HERE, cx));
        buttons.push(
            pill_button("show-here", label, PillKind::Quiet, cx).on_click(move |_, window, cx| {
                workspace.update(cx, |workspace, cx| workspace.go_to_host(&HERE, window, cx))
            }),
        );
    }
    buttons
}

/// In place of the panes of a remote host that is not connected.
fn remote_view(workspace: &Entity<Workspace>, cx: &App) -> AnyElement {
    let core = workspace.read(cx).core().read(cx);
    let status = hosts::status_of(core, cx);
    let name = hosts::name_of(core.host(), cx);
    let view = match &status {
        Some(HostStatus::Connecting | HostStatus::Connected) => {
            waiting(format!("Connecting to {name}…"), cx)
        }
        Some(status) => message(
            Icon::Alert,
            name,
            format!("{}.", status.text().trim_end_matches('.')).into(),
            cx,
        ),
        None => message(Icon::Alert, "Host Removed", REMOVED.into(), cx),
    };
    view.child(buttons().children(remote_buttons(workspace, status.as_ref(), cx)))
        .into_any_element()
}

const REMOVED: &str = "This host is not in your list any more.";

/// What the user reads over the panes.
fn line(trouble: &Trouble) -> SharedString {
    match trouble {
        Trouble::Connecting => "Reconnecting…".into(),
        Trouble::Starting => "Starting the Rex server…".into(),
        Trouble::Stopping => "Stopping the Rex server…".into(),
        Trouble::NotRunning(Some(why)) => why.clone(),
        Trouble::NotRunning(None) => "The Rex server has stopped.".into(),
        Trouble::Unreachable(why) => format!("Cannot reach the Rex server. {why}").into(),
        Trouble::RestartAsked => format!("Restart the Rex server? {RESTART_ENDS}").into(),
        Trouble::Outdated => OUTDATED.into(),
        Trouble::Refused(why) => why.into(),
    }
}

/// What the user reads over the panes, with the main button.
#[cfg(test)]
pub fn shown_line(core: &Core) -> Option<(SharedString, Option<&'static str>)> {
    let trouble = trouble(core.state(), core.server_start()).filter(|_| core.is_down())?;
    let button = remedies(&trouble).first().map(|(label, _)| *label);
    Some((line(&trouble), button))
}

/// Over the panes, when the connection is lost: they stay as they were. `None` when all is well,
/// or when the connection was cut only a moment ago.
pub fn lost_connection(
    workspace: &Entity<Workspace>,
    window: &Window,
    cx: &App,
) -> Option<AnyElement> {
    let core = workspace.read(cx).core();
    if !core.read(cx).is_down() {
        return None;
    }
    if *core.read(cx).host() != hosts::HERE {
        let status = hosts::status_of(core.read(cx), cx);
        let name = hosts::name_of(core.read(cx).host(), cx);
        let text = match &status {
            Some(HostStatus::Connected) => return None,
            Some(HostStatus::Connecting) => format!("Reconnecting to {name}…"),
            Some(status) => format!("{name}: {}", status.text()),
            None => REMOVED.to_owned(),
        };
        let icon = Icon::Alert.view(px(14.));
        let icon = icon.text_color(Theme::get(cx).palette.warning);
        let buttons = remote_buttons(workspace, status.as_ref(), cx);
        return Some(capsule(icon, text, buttons, window, cx).into_any_element());
    }
    let trouble = trouble(core.read(cx).state(), core.read(cx).server_start())?;
    let text = line(&trouble);
    let buttons = remedy_buttons(core, &trouble, cx);
    let color = Theme::get(cx).surfaces.text_secondary;
    let icon = match buttons.is_empty() {
        false => Icon::Plug
            .view(px(14.))
            .text_color(color)
            .into_any_element(),
        true => working("reconnecting", None, color).into_any_element(),
    };
    Some(capsule(icon, text, buttons, window, cx).into_any_element())
}

/// A line over what stays on screen, with its buttons.
pub fn capsule(
    icon: impl IntoElement,
    text: impl Into<SharedString>,
    buttons: Vec<Stateful<Div>>,
    window: &Window,
    cx: &App,
) -> Div {
    let has_button = !buttons.is_empty();
    popup(Elevation::Popup, window, cx)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.))
        .max_w_full()
        .h(px(36.))
        .pl(px(14.))
        .pr(if has_button { px(6.) } else { px(14.) })
        .rounded(px(18.))
        .occlude()
        .text_role(TextRole::Row)
        .child(icon)
        .child(div().min_w_0().truncate().child(text.into()))
        .child(div().flex().flex_none().gap(px(6.)).children(buttons))
}

fn centered() -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .px(px(40.))
        .text_center()
}

/// Fills a pane that has nothing else to show.
pub fn message(icon: Icon, title: impl Into<SharedString>, text: SharedString, cx: &App) -> Div {
    let palette = &Theme::get(cx).palette;
    centered()
        .child(icon.view(px(28.)).text_color(palette.content_tertiary))
        .child(
            div()
                .mt(px(12.))
                .text_role(TextRole::Title)
                .text_color(palette.content)
                .child(title.into()),
        )
        .child(
            div()
                .mt(px(4.))
                .max_w(px(440.))
                .text_role(TextRole::Row)
                .text_color(palette.content_secondary)
                .child(text),
        )
}

fn waiting(title: impl Into<SharedString>, cx: &App) -> Div {
    let color = Theme::get(cx).palette.content_secondary;
    centered().child(working("waiting", None, color)).child(
        div()
            .mt(px(10.))
            .text_role(TextRole::Row)
            .text_color(color)
            .child(title.into()),
    )
}

fn buttons() -> Div {
    div().flex().gap(px(8.)).mt(px(16.))
}

fn remedy_buttons(core: &Entity<Core>, trouble: &Trouble, cx: &App) -> Vec<Stateful<Div>> {
    let mut kind = PillKind::Main;
    let mut buttons = Vec::new();
    for (label, run) in remedies(trouble) {
        let core = core.clone();
        let button = button(label, kind, cx);
        buttons.push(button.on_click(move |_, _, cx| core.update(cx, run)));
        kind = PillKind::Quiet;
    }
    buttons
}

fn button(label: &'static str, kind: PillKind, cx: &App) -> Stateful<Div> {
    pill_button(label, label, kind, cx)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(connection: ConnectionState, start: ServerStart) -> Option<Trouble> {
        let state = State {
            connection,
            ..Default::default()
        };
        trouble(&state, &start)
    }

    fn lost(error: Error) -> ConnectionState {
        ConnectionState::Reconnecting { attempt: 1, error }
    }

    #[test]
    fn only_a_stopped_server_can_be_started() {
        assert_eq!(
            found(ConnectionState::Connected, ServerStart::NotAsked),
            None
        );
        let stopped = found(lost(Error::ServerNotRunning), ServerStart::NotAsked).unwrap();
        assert_eq!(remedies(&stopped)[0].0, "Start Server");
        let refused = found(
            ConnectionState::Failed(Error::WrongUser),
            ServerStart::NotAsked,
        );
        assert_eq!(remedies(&refused.unwrap())[0].0, "Try Again");
    }

    #[test]
    fn a_failed_start_says_why() {
        let failed = ServerStart::Failed("no rex".into());
        let found = found(lost(Error::ServerNotRunning), failed);
        assert_eq!(found, Some(Trouble::NotRunning(Some("no rex".into()))));
    }

    #[test]
    fn a_restart_is_asked_about_first() {
        let silent = || lost(Error::Unreachable("no answer".into()));
        let trouble = found(silent(), ServerStart::NotAsked).unwrap();
        assert_eq!(remedies(&trouble)[1].0, "Restart Server…");
        let asked = found(silent(), ServerStart::RestartAsked).unwrap();
        assert_eq!(remedies(&asked)[0].0, "Restart Server");
        let refused = found(silent(), ServerStart::Failed("no".into()));
        assert_eq!(refused, Some(Trouble::Unreachable("no".into())));
    }
}
