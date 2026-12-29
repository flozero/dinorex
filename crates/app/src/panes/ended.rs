//! Over a pane whose program has ended. Its last screen stays under it.

use crate::server_view::capsule;
use crate::workspace::Workspace;
use dinorex_ui::{Icon, PillKind, Theme, pill_button};
use gpui::{App, Entity, IntoElement, Pixels, Window, div, prelude::*, px};
use rex_client::{BlockId, SessionId};

pub fn ended(
    workspace: &Entity<Workspace>,
    session: &SessionId,
    block: &BlockId,
    exit_code: i64,
    window: &Window,
    cx: &App,
) -> impl IntoElement + use<> {
    const MARGIN: Pixels = px(9.);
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
    let (workspace, session, block) = (workspace.clone(), session.clone(), block.clone());
    let close = pill_button("close-ended", "Close Pane", PillKind::Quiet, cx).on_click(
        move |_, window, cx| {
            workspace.update(cx, |workspace, cx| {
                workspace.close_pane(&session, &block, window, cx)
            })
        },
    );
    let icon = icon.view(px(14.)).text_color(color);
    div()
        .absolute()
        .bottom(MARGIN)
        .left(MARGIN)
        .right(MARGIN)
        .flex()
        .justify_center()
        .child(capsule(icon, text, vec![close], window, cx))
}
