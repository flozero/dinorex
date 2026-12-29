//! The hint at the bottom of the panes: a capsule, or a panel with every key.

use super::{Hint, Row};
use crate::workspace::Workspace;
use dinorex_ui::{Elevation, Motion, Settings, TextRole, Theme, Typography, fading_text, hairline};
use gpui::{AnyElement, App, Div, Edges, Entity, MouseButton, Pixels, Window, div, prelude::*, px};
use gpui_base::motion::Presence;

const ABOVE_EDGE: Pixels = px(26.);
const CAPSULE_HEIGHT: Pixels = px(32.);
const PANEL_RADIUS: Pixels = px(16.);
const MODE_RADIUS: Pixels = px(14.);
const PADDING_X: Pixels = px(22.);
const PADDING_Y: Pixels = px(16.);
const COLUMN: Pixels = px(162.);
const MODE_COLUMN: Pixels = px(210.);
/// On each side of the line between two columns.
const BESIDE_LINE: Pixels = px(29.);
const ROW: Pixels = px(23.);
/// The chip and the room under it.
const HEAD: Pixels = px(34.);
/// The most rows before a second column.
const ONE_COLUMN: usize = 4;
const ONE_MODE_COLUMN: usize = 10;

pub fn layer(
    workspace: &Entity<Workspace>,
    around: Edges<Pixels>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let now = workspace.read(cx).hint(cx);
    let last = window.use_keyed_state("last-hint", cx, |_, _| None);
    let motion = match now.is_some() {
        true => Motion::PopupIn,
        false => Motion::PopupOut,
    };
    let presence = Presence::new("hint", now.is_some())
        .transition(motion.transition(Settings::get(cx).animation))
        .sample(window, cx);
    if now.is_some() {
        last.update(cx, |last, _| last.clone_from(&now));
    }
    if !presence.should_render() {
        return None;
    }
    // It fades out as it was.
    let hint = now.or_else(|| last.read(cx).clone())?;
    let room = window.viewport_size().height - around.bottom - ABOVE_EDGE * 2.;
    let card = match hint.is_full {
        true => panel(&hint, room, window, cx),
        false => capsule(&hint, window, cx),
    };
    let toggle = workspace.clone();
    let card = card
        .id("hint")
        .occlude()
        // The keyboard stays where it is.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, _, cx| toggle.update(cx, |workspace, cx| workspace.toggle_hint(cx)));
    let row = div()
        .absolute()
        .left(around.left)
        .right(around.right)
        .bottom(around.bottom + ABOVE_EDGE)
        .flex()
        .justify_center()
        .opacity(presence.progress)
        .child(card);
    Some(row.into_any_element())
}

fn surface(is_mode: bool, window: &Window, cx: &App) -> Div {
    let theme = Theme::get(cx);
    let surfaces = &theme.surfaces;
    let (fill, edge) = match is_mode {
        true => (surfaces.mode_hint, surfaces.mode_hint_edge),
        false => (surfaces.hint, surfaces.hint_edge),
    };
    div()
        .bg(fill)
        .border(hairline(window))
        .border_color(edge)
        .shadow(Elevation::Popup.shadows(theme.dark, hairline(window)))
        .text_role(TextRole::Row)
        .text_color(surfaces.text)
}

fn capsule(hint: &Hint, window: &Window, cx: &App) -> Div {
    let surfaces = &Theme::get(cx).surfaces;
    let capsule = surface(hint.is_mode, window, cx)
        .flex()
        .items_center()
        .gap(px(12.))
        .h(CAPSULE_HEIGHT)
        .px(px(8.))
        .pr(px(14.))
        .rounded(CAPSULE_HEIGHT / 2.)
        .child(chip(hint, cx));
    if !hint.is_short {
        return capsule.child(div().text_color(surfaces.text_secondary).child("Show Keys"));
    }
    let pair = |row: &Row| {
        div()
            .flex()
            .gap(px(6.))
            .when(row.is_dim, |pair| pair.opacity(DIMMED))
            .child(row.title.clone())
            .child(
                div()
                    .text_color(surfaces.text_secondary)
                    .child(row.keys.clone()),
            )
    };
    capsule
        .children(hint.rows.iter().map(pair))
        .children(leave(hint, cx))
}

fn panel(hint: &Hint, room: Pixels, window: &Window, cx: &App) -> Div {
    let (radius, width, one_column) = match hint.is_mode {
        true => (MODE_RADIUS, MODE_COLUMN, ONE_MODE_COLUMN),
        false => (PANEL_RADIUS, COLUMN, ONE_COLUMN),
    };
    let most = ((room - HEAD - PADDING_Y * 2.) / ROW).max(1.) as usize;
    let count = hint.rows.len();
    let columns = match count <= one_column.min(most) {
        true => 1,
        false => count.div_ceil(most).max(2),
    };
    let per_column = count.div_ceil(columns).max(1);
    let line = Theme::get(cx).surfaces.popup_divider;
    let column = |(index, rows): (usize, &[Row])| {
        let rows = rows.iter().map(panel_row);
        let column = div().w(width).children(rows);
        match index {
            0 => column,
            // The padding is a part of the width.
            _ => column
                .w(width + BESIDE_LINE)
                .ml(BESIDE_LINE)
                .pl(BESIDE_LINE)
                .border_l_1()
                .border_color(line),
        }
    };
    surface(hint.is_mode, window, cx)
        .rounded(radius)
        .px(PADDING_X)
        .py(PADDING_Y)
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .h(HEAD)
                .child(chip(hint, cx))
                .children(leave(hint, cx)),
        )
        .child(
            div()
                .flex()
                .children(hint.rows.chunks(per_column).enumerate().map(column)),
        )
}

const DIMMED: f32 = 0.45;

fn panel_row(row: &Row) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .h(ROW)
        .when(row.is_dim, |line| line.opacity(DIMMED))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(fading_text(row.title.clone())),
        )
        .child(div().flex_none().child(row.keys.clone()))
}

fn chip(hint: &Hint, cx: &App) -> Div {
    let surfaces = &Theme::get(cx).surfaces;
    let chip = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .px(px(9.))
        .rounded_full()
        .child(hint.chip.clone());
    match hint.is_mode {
        true => chip
            .h(px(18.))
            .bg(surfaces.key_mode)
            .text_role(TextRole::Chip)
            .text_color(surfaces.on_key_mode),
        false => chip.h(px(20.)).min_w(px(36.)).bg(surfaces.button_active),
    }
}

/// What Escape does.
fn leave(hint: &Hint, cx: &App) -> Option<Div> {
    let color = Theme::get(cx).surfaces.text_tertiary;
    let what = match hint.is_mode {
        true => "Exit",
        false => "Cancel",
    };
    hint.escapes.then(|| {
        div()
            .flex()
            .flex_none()
            .gap(px(6.))
            .text_color(color)
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child("Esc"))
            .child(what)
    })
}
