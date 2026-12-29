//! What the window says when there is no tab to show, or no server.

use crate::core::{Core, ServerStart};
use crate::failure::sentence;
use crate::workspace::Workspace;
use dinorex_ui::{
    Elevation, Icon, PillKind, TextRole, Theme, Typography, pill_button, popup, working,
};
use gpui::{
    AnyElement, App, ClickEvent, Div, Entity, SharedString, Stateful, Window, div, prelude::*, px,
};
use rex_client::{ConnectionState, Error, State};

/// What there is to say about the server.
#[derive(Clone, Debug, PartialEq)]
enum Trouble {
    Connecting,
    Starting,
    NotRunning(Option<SharedString>),
    Unreachable(String),
    /// Trying again by itself will not help.
    Refused(String),
}

fn trouble(state: &State, start: &ServerStart) -> Option<Trouble> {
    let trouble = match &state.connection {
        ConnectionState::Connected => return None,
        ConnectionState::Connecting | ConnectionState::Closed => Trouble::Connecting,
        ConnectionState::Failed(Error::Incompatible(_)) => {
            Trouble::Refused("This Rex server needs another version of dinorex.".to_owned())
        }
        ConnectionState::Failed(error) => Trouble::Refused(sentence(error)),
        ConnectionState::Reconnecting { error, .. } => match (error, start) {
            (_, ServerStart::Starting) => Trouble::Starting,
            (Error::ServerNotRunning, ServerStart::Failed(why)) => {
                Trouble::NotRunning(Some(why.clone()))
            }
            (Error::ServerNotRunning, ServerStart::NotAsked) => Trouble::NotRunning(None),
            // The server has just closed the connection: the next attempt tells more.
            (Error::ConnectionLost, _) => Trouble::Connecting,
            // The title already says that it cannot be reached.
            (Error::Unreachable(why), _) => Trouble::Unreachable(sentence(why)),
            (error, _) => Trouble::Unreachable(sentence(error)),
        },
    };
    Some(trouble)
}

type OnClick = fn(&mut Core, &mut gpui::Context<Core>);

/// The buttons that can help, the main one first.
fn remedies(trouble: &Trouble) -> Vec<(&'static str, OnClick)> {
    let retry: OnClick = |core, _| core.rex().retry_now();
    match trouble {
        Trouble::Connecting | Trouble::Starting => vec![],
        Trouble::NotRunning(_) => vec![
            ("Start Server", |core, cx| core.start_server(cx)),
            ("Try Again", retry),
        ],
        Trouble::Unreachable(_) | Trouble::Refused(_) => vec![("Try Again", retry)],
    }
}

/// Fills the pane when there is no tab.
pub fn empty_view(workspace: &Entity<Workspace>, cx: &App) -> AnyElement {
    let core = workspace.read(cx).core();
    let state = core.read(cx).state();
    if !state.is_connected() && !core.read(cx).is_down() {
        // It is most often there in a blink.
        return div().into_any_element();
    }
    let Some(trouble) = trouble(state, core.read(cx).server_start()) else {
        let (title, text, action) = match workspace.read(cx).session(cx) {
            Some(_) => ("No Tab", "This session is empty.", "tab.new"),
            None => (
                "No Session",
                "Sessions keep your terminals running.",
                "session.new",
            ),
        };
        let button = button(crate::actions::find(action).title, PillKind::Main, cx).on_click(
            move |_: &ClickEvent, window, cx| {
                window.dispatch_action(Box::new(crate::actions::Run(action)), cx)
            },
        );
        return message(Icon::Terminal, title, text.into(), cx)
            .child(buttons().child(button))
            .into_any_element();
    };
    let (icon, title, text): (_, _, SharedString) = match &trouble {
        Trouble::Connecting => (None, "Connecting…", "".into()),
        Trouble::Starting => (None, "Starting the Rex Server…", "".into()),
        Trouble::NotRunning(why) => (
            Some(Icon::Plug),
            "The Rex Server Is Not Running",
            why.clone()
                .unwrap_or("Start it to open your sessions.".into()),
        ),
        Trouble::Unreachable(why) => (Some(Icon::Plug), "Cannot Reach the Rex Server", why.into()),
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
    let remedies = remedies(&trouble).into_iter().enumerate();
    let kind = |index| match index {
        0 => PillKind::Main,
        _ => PillKind::Quiet,
    };
    let actions = remedies.map(|(index, (label, run))| remedy(core, label, run, kind(index), cx));
    view.child(buttons().children(actions)).into_any_element()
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
    let trouble = trouble(core.read(cx).state(), core.read(cx).server_start())?;
    let text: SharedString = match &trouble {
        Trouble::Connecting => "Reconnecting…".into(),
        Trouble::Starting => "Starting the Rex server…".into(),
        Trouble::NotRunning(Some(why)) => why.clone(),
        Trouble::NotRunning(None) => "The Rex server has stopped.".into(),
        Trouble::Unreachable(why) => format!("Cannot reach the Rex server. {why}").into(),
        Trouble::Refused(why) => why.into(),
    };
    let first = remedies(&trouble).into_iter().next();
    let color = Theme::get(cx).surfaces.text_secondary;
    let icon = match first {
        Some(_) => Icon::Plug
            .view(px(14.))
            .text_color(color)
            .into_any_element(),
        None => working("reconnecting", None, color).into_any_element(),
    };
    let button = first.map(|(label, run)| remedy(core, label, run, PillKind::Main, cx));
    Some(capsule(icon, text, button, window, cx).into_any_element())
}

/// A line over what stays on screen, with at most one button.
pub fn capsule(
    icon: impl IntoElement,
    text: impl Into<SharedString>,
    button: Option<impl IntoElement>,
    window: &Window,
    cx: &App,
) -> Div {
    let has_button = button.is_some();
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
        .children(button)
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

fn message(icon: Icon, title: &'static str, text: SharedString, cx: &App) -> Div {
    let palette = &Theme::get(cx).palette;
    centered()
        .child(icon.view(px(28.)).text_color(palette.content_tertiary))
        .child(
            div()
                .mt(px(12.))
                .text_role(TextRole::Title)
                .text_color(palette.content)
                .child(title),
        )
        .child(
            div()
                .mt(px(4.))
                .text_role(TextRole::Row)
                .text_color(palette.content_secondary)
                .child(text),
        )
}

fn waiting(title: &'static str, cx: &App) -> Div {
    let color = Theme::get(cx).palette.content_secondary;
    centered().child(working("waiting", None, color)).child(
        div()
            .mt(px(10.))
            .text_role(TextRole::Row)
            .text_color(color)
            .child(title),
    )
}

fn buttons() -> Div {
    div().flex().gap(px(8.)).mt(px(16.))
}

fn remedy(
    core: &Entity<Core>,
    label: &'static str,
    run: OnClick,
    kind: PillKind,
    cx: &App,
) -> Stateful<Div> {
    let core = core.clone();
    button(label, kind, cx).on_click(move |_, _, cx| core.update(cx, run))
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
}
