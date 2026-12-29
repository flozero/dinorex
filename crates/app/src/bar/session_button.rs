//! The button of the session, at the start of the bar. It opens the list of sessions.

use crate::hosts;
use crate::workspace::{Named, Workspace};
use dinorex_ui::{
    AnimationStyle, Icon, Metrics, Motion, TextRole, Theme, Tooltip, Typography, attention_dot,
    fading_text, text_width,
};
use gpui::{
    AnyElement, App, Entity, IntoElement, MouseButton, MouseDownEvent, Pixels, SharedString,
    Window, div, prelude::*, px,
};
use gpui_base::motion::transition;
use rex_client::Session;

const LEADING: Pixels = px(9.);
const ICON: Pixels = px(18.);
const GAP: Pixels = px(6.);
const TRAILING: Pixels = px(9.);
const WIDEST: Pixels = px(224.);
/// Lower than usual: the button has just the room for two lines.
const FIRST_LINE: Pixels = px(15.);
const HOST: TextRole = TextRole::Keycap;

/// What the button says beside its icon.
#[derive(Clone)]
pub struct Label {
    pub session: SharedString,
    /// The name of a remote host.
    pub host: Option<SharedString>,
}

/// The width of the button with this label, or with its icon only. The bar needs it before it
/// draws the tabs.
pub fn width(label: Option<&Label>, window: &Window) -> Pixels {
    let label = label.map_or(px(0.), |label| {
        let session = text_width(&label.session, TextRole::SessionName, window);
        let host = label.host.as_ref();
        let host = host.map_or(px(0.), |host| text_width(host, HOST, window));
        GAP + session.max(host)
    });
    (LEADING + ICON + label + TRAILING).ceil().min(WIDEST)
}

pub fn session_button(
    workspace: &Entity<Workspace>,
    label: Option<Label>,
    width: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let metrics = Metrics::get(cx);
    let state = workspace.read(cx);
    let open = state.is_picking("sessions");
    let named = state.session_id().cloned().map(Named::Session);
    let opener = state.openers.sessions.clone();
    let waits = hosts::cores(cx).any(|core| {
        let is_shown =
            |session: &Session| core == state.core() && Some(&session.id) == state.session_id();
        let core = core.read(cx);
        let mut sessions = core.state().sessions.iter();
        sessions.any(|session| !is_shown(session) && core.session_wants_attention(session))
    });
    let asked = named.as_ref().and_then(|named| state.asked_about(named));

    let hovered = window.use_keyed_state("session-button-hover", cx, |_, _| false);
    let target = if *hovered.read(cx) { 1. } else { 0. };
    let policy = Motion::Hover.transition(AnimationStyle::Snappy);
    let hover = transition("session-button-fill", target, policy, window, cx);
    let theme = Theme::get(cx);
    let (text, icon) = (theme.surfaces.text, theme.surfaces.bar_icon);
    let fill = match open {
        true => theme.surfaces.button_active,
        false => theme.surfaces.button_hover.opacity(hover),
    };

    let button = div()
        .id("session-button")
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(GAP)
        .w(width)
        .h(metrics.tab_track_height)
        .pl(LEADING)
        .pr(TRAILING)
        .rounded(metrics.tab_track_height / 2.)
        .bg(fill)
        .text_role(TextRole::SessionName)
        .text_color(text)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .flex_none()
                .justify_center()
                .w(ICON)
                .child(Icon::Session.view(px(15.)).text_color(icon)),
        )
        .relative()
        .children(waits.then(|| {
            // At the top right of the icon.
            let dot = attention_dot(cx).absolute();
            dot.left(LEADING + ICON - px(4.))
                .top((metrics.tab_track_height - ICON) / 2.)
        }))
        .children(label.map(|label| {
            let host = label.host.map(|host| {
                let host = div().text_role(HOST).child(fading_text(host));
                host.text_color(icon)
            });
            div()
                .flex_1()
                .min_w_0()
                .when(host.is_some(), |lines| lines.line_height(FIRST_LINE))
                .child(fading_text(label.session))
                .children(host)
        }))
        .child(opener.mark())
        .children(asked.map(|target| target.mark()))
        .on_hover(move |is_hovered, _, cx| {
            hovered.update(cx, |hovered, cx| {
                *hovered = *is_hovered;
                cx.notify();
            })
        });
    let (click, menu) = (workspace.clone(), workspace.clone());
    let tooltip =
        Tooltip::new("Change Session").shortcut(crate::actions::shortcut("session.switch", cx));
    button
        .when(!open, |button| button.tooltip(tooltip.build()))
        .on_click(move |_, window, cx| {
            click.update(cx, |workspace, cx| workspace.toggle_sessions(window, cx));
        })
        .on_mouse_down(
            MouseButton::Right,
            move |event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                let Some(named) = named.clone() else { return };
                menu.update(cx, |workspace, cx| {
                    workspace.open_menu(named, event.position, window, cx)
                });
            },
        )
        .into_any_element()
}
