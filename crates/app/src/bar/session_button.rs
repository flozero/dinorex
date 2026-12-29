//! The button of the session, at the start of the bar. It opens the list of sessions.

use crate::workspace::{Named, Workspace};
use dinorex_ui::{
    AnimationStyle, Icon, Metrics, Motion, TextRole, Theme, Tooltip, Typography, fading_text,
    text_field,
};
use gpui::{
    AnyElement, App, Entity, IntoElement, MouseButton, MouseDownEvent, Pixels, SharedString,
    Window, div, prelude::*, px,
};
use gpui_base::motion::transition;

const LEADING: Pixels = px(9.);
const ICON: Pixels = px(18.);
const GAP: Pixels = px(6.);
const TRAILING: Pixels = px(9.);
const WIDEST: Pixels = px(224.);

/// The width of the button with this name. The bar needs it before it draws the tabs.
pub fn width(name: &SharedString, window: &mut Window) -> Pixels {
    let mut style = window.text_style();
    style.font_family = dinorex_ui::UI_FONT.into();
    style.font_weight = gpui::FontWeight::SEMIBOLD;
    let run = style.to_run(name.len());
    let size = dinorex_ui::ui_font_size(13.);
    let text = window.text_system();
    let line = text.shape_line(name.clone(), size, &[run], None);
    let wanted = LEADING + ICON + GAP + line.width() + TRAILING;
    wanted.ceil().min(WIDEST)
}

pub fn session_button(
    workspace: &Entity<Workspace>,
    name: SharedString,
    width: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let metrics = Metrics::get(cx);
    let state = workspace.read(cx);
    let open = state.sessions_are_open();
    let named = state.session_id().cloned().map(Named::Session);
    let field = named
        .as_ref()
        .and_then(|named| state.rename_field(named))
        .cloned();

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

    let name = match &field {
        Some(input) => crate::rename_field::rename_field(workspace, text_field(input, cx)),
        None => fading_text(name).into_any_element(),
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
        .child(div().flex_1().min_w_0().child(name))
        .children(asked.map(|target| target.mark()))
        .on_hover(move |is_hovered, _, cx| {
            hovered.update(cx, |hovered, cx| {
                *hovered = *is_hovered;
                cx.notify();
            })
        });
    if field.is_some() {
        return button.into_any_element();
    }
    let (click, menu) = (workspace.clone(), workspace.clone());
    let tooltip =
        Tooltip::new("Change Session").shortcut(crate::actions::shortcut("session.change"));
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
