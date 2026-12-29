//! Over a pane whose program has ended. Its last screen stays under it.

use crate::server_view::capsule;
use crate::workspace::{Named, Workspace};
use dinorex_ui::{Icon, PillKind, Theme, pill_button};
use gpui::{AnyElement, App, Div, Entity, Hsla, Pixels, Stateful, Window, div, prelude::*, px};

pub fn ended(
    workspace: &Entity<Workspace>,
    pane: Named,
    exit_code: i64,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let theme = Theme::get(cx);
    let (icon, color, text) = match exit_code {
        0 => (
            Icon::Done,
            theme.surfaces.text_secondary,
            "The program has ended.".to_owned(),
        ),
        // A signal ended it.
        -1 => (
            Icon::Warning,
            theme.palette.warning,
            "The program was stopped.".to_owned(),
        ),
        code => (
            Icon::Warning,
            theme.palette.danger,
            format!("The program has failed with code {code}."),
        ),
    };
    let close = close_button(workspace, pane, cx);
    says((icon, color), text, vec![close], window, cx)
}

pub fn close_button(workspace: &Entity<Workspace>, pane: Named, cx: &App) -> Stateful<Div> {
    let workspace = workspace.clone();
    pill_button("close-ended", "Close Pane", PillKind::Quiet, cx).on_click(move |_, window, cx| {
        if let Named::Pane(session, block) = &pane {
            workspace.update(cx, |workspace, cx| {
                workspace.close_pane(session, block, window, cx)
            })
        }
    })
}

/// A line at the bottom of the pane.
pub fn says(
    (icon, color): (Icon, Hsla),
    text: String,
    buttons: Vec<Stateful<Div>>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    const MARGIN: Pixels = px(9.);
    let icon = icon.view(px(14.)).text_color(color);
    div()
        .absolute()
        .bottom(MARGIN)
        .left(MARGIN)
        .right(MARGIN)
        .flex()
        .justify_center()
        .child(capsule(icon, text, buttons, window, cx))
        .into_any_element()
}
