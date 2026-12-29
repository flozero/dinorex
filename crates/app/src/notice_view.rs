//! What the window says when there is no tab to show, or no server.

use crate::core::{Core, ServerStart};
use crate::workspace::Workspace;
use dinorex_ui::{Elevation, Icon, TextRole, Theme, Typography, popup, working};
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

/// Errors start with a small letter and have no point at the end.
fn sentence(error: impl ToString) -> String {
    let text = error.to_string();
    let mut letters = text.chars();
    match letters.next() {
        Some(first) => format!("{}{}.", first.to_uppercase(), letters.as_str()),
        None => text,
    }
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
    let Some(trouble) = trouble(state, core.read(cx).server_start()) else {
        let (title, text, action) = match workspace.read(cx).session(cx) {
            Some(_) => ("No Tab", "This session is empty.", "tab.new"),
            None => (
                "No Session",
                "Sessions keep your terminals running.",
                "session.new",
            ),
        };
        let button = button(crate::actions::find(action).title, true, cx).on_click(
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
    let actions = remedies.map(|(index, (label, run))| remedy(core, label, run, index == 0, cx));
    view.child(buttons().children(actions)).into_any_element()
}

/// Over the panes, when the connection is lost: they stay as they were.
pub fn lost_connection(
    workspace: &Entity<Workspace>,
    window: &Window,
    cx: &App,
) -> Option<AnyElement> {
    let core = workspace.read(cx).core();
    let trouble = trouble(core.read(cx).state(), core.read(cx).server_start())?;
    let text: SharedString = match &trouble {
        Trouble::Connecting => "Reconnecting…".into(),
        Trouble::Starting => "Starting the Rex server…".into(),
        Trouble::NotRunning(Some(why)) => why.clone(),
        Trouble::NotRunning(None) => "The Rex server has stopped.".into(),
        Trouble::Unreachable(why) => format!("Cannot reach the Rex server. {why}").into(),
        Trouble::Refused(why) => why.into(),
    };
    let surfaces = &Theme::get(cx).surfaces;
    let first = remedies(&trouble).into_iter().next();
    let capsule = popup(Elevation::Popup, window, cx)
        .flex()
        .items_center()
        .gap(px(10.))
        .h(px(36.))
        .px(px(14.))
        .rounded(px(18.))
        .occlude()
        .text_role(TextRole::Row)
        .child(match first {
            Some(_) => Icon::Plug
                .view(px(14.))
                .text_color(surfaces.text_secondary)
                .into_any_element(),
            None => working("reconnecting", None, surfaces.text_secondary).into_any_element(),
        })
        .child(text)
        .children(first.map(|(label, run)| remedy(core, label, run, true, cx).mr(px(-8.))));
    let view = div()
        .absolute()
        .top(px(12.))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(capsule);
    Some(view.into_any_element())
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
    main: bool,
    cx: &App,
) -> Stateful<Div> {
    let core = core.clone();
    button(label, main, cx).on_click(move |_, _, cx| core.update(cx, run))
}

fn button(label: &'static str, main: bool, cx: &App) -> Stateful<Div> {
    let theme = Theme::get(cx);
    let (fill, text) = match main {
        true => (theme.palette.accent_solid, theme.surfaces.on_selection),
        false => (theme.surfaces.button_active, theme.palette.content),
    };
    div()
        .id(label)
        .flex()
        .items_center()
        .h(px(26.))
        .px(px(12.))
        .rounded(px(13.))
        .bg(fill)
        .hover(|button| button.opacity(0.9))
        .text_role(TextRole::Row)
        .text_color(text)
        .child(label)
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
    fn errors_become_sentences() {
        assert_eq!(
            sentence(Error::ServerNotRunning),
            "The Rex server is not running."
        );
    }
}
