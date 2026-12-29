//! Under the list: the filter, and the buttons that add sessions.

use crate::actions::{dispatch, shortcut};
use crate::hosts;
use crate::workspace::Workspace;
use dinorex_ui::{
    Icon, Metrics, Motion, Settings, TextRole, Theme, Tooltip, Typography, icon_button, text_field,
};
use gpui::{App, Div, Entity, KeyDownEvent, Pixels, Window, div, prelude::*, px};
use gpui_base::motion::transition;

/// The filter, closed.
const CIRCLE: Pixels = px(30.);

pub fn footer(
    workspace: &Entity<Workspace>,
    width: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let metrics = Metrics::get(cx);
    div()
        .relative()
        .flex_none()
        .h(metrics.sidebar_footer)
        .w(width)
        .child(
            div()
                .absolute()
                .right(metrics.sidebar_inset + px(0.5))
                .top(px(5.5))
                .flex()
                .gap(px(2.))
                .child(
                    icon_button("new-session", Icon::SessionPlus)
                        .sidebar()
                        .tooltip(Tooltip::new("New Session").shortcut(shortcut("session.new", cx)))
                        .on_click(|_, window, cx| dispatch("session.new", window, cx)),
                )
                .child(
                    icon_button("add-host", Icon::HostPlus)
                        .sidebar()
                        .tooltip(Tooltip::new("Add Remote Host"))
                        .on_click(|_, window, cx| dispatch("client.host.add", window, cx)),
                ),
        )
        .child(filter(workspace, width, window, cx))
}

fn filter(
    workspace: &Entity<Workspace>,
    width: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let metrics = Metrics::get(cx);
    let state = workspace.read(cx).filter();
    let (open, input) = (state.open, state.input.clone());
    let written = !input.read(cx).value().is_empty();
    let policy = Motion::Filter.transition(Settings::get(cx).animation);
    let share = transition(
        "filter-open",
        if open { 1. } else { 0. },
        policy,
        window,
        cx,
    );
    let full = width - metrics.sidebar_inset * 2.;
    let field = text_field(&input, cx);

    let surfaces = &Theme::get(cx).surfaces;
    // Closed, the icon is the circle itself. Open, it is inside the field.
    let icon = Icon::Filter.view(px(15.)).text_color(surfaces.bar_icon);
    let (hover, key, clear) = (workspace.clone(), workspace.clone(), workspace.clone());
    let (press, choose) = (workspace.clone(), workspace.clone());
    div()
        .id("filter")
        .absolute()
        .left(metrics.sidebar_inset)
        .top(px(4.5))
        .flex()
        .items_center()
        .h(CIRCLE)
        .w(CIRCLE + (full - CIRCLE) * share)
        .rounded(CIRCLE / 2.)
        .overflow_hidden()
        // Opaque enough to hide the buttons it covers.
        .when(share > 0., |filter| {
            filter
                .bg(surfaces.window.blend(surfaces.tab_track.opacity(share)))
                .occlude()
        })
        .on_hover(move |hovered, window, cx| {
            hover.update(cx, |workspace, cx| {
                workspace.hover_filter(*hovered, window, cx)
            })
        })
        .on_click(move |_, window, cx| {
            press.update(cx, |workspace, cx| workspace.focus_filter(window, cx))
        })
        .capture_key_down(move |event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "escape" {
                cx.stop_propagation();
                key.update(cx, |workspace, cx| workspace.clear_filter(window, cx));
            }
        })
        .child(
            div()
                .flex()
                .flex_none()
                .justify_center()
                .w(CIRCLE)
                .child(icon),
        )
        .when(share > 0., |filter| {
            filter.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .opacity(share)
                    .text_role(TextRole::Row)
                    .text_color(surfaces.text)
                    .child(field),
            )
        })
        .when(share > 0. && hosts::has_remote(cx), |filter| {
            filter.child(
                icon_button("filter-hosts", Icon::Server)
                    .sidebar()
                    .tooltip(Tooltip::new("Choose Hosts"))
                    .on_click(move |event, window, cx| {
                        cx.stop_propagation();
                        choose.update(cx, |workspace, cx| {
                            workspace.open_filter_menu(Some(event.position()), window, cx)
                        });
                    }),
            )
        })
        .when(written, |filter| {
            filter.child(
                div()
                    .id("clear-filter")
                    .flex_none()
                    .px(px(8.))
                    .child(
                        Icon::ClearText
                            .view(px(13.))
                            .text_color(surfaces.text_tertiary),
                    )
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        clear.update(cx, |workspace, cx| workspace.clear_filter(window, cx));
                    }),
            )
        })
}
