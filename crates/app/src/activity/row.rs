//! One pane of the activity, and the title of a group.

use crate::core::{Entry, Group, Kind, Report};
use crate::tab_parts::badge_color;
use dinorex_ui::color::readable;
use dinorex_ui::{Icon, TextRole, Theme, Typography, fading_text, tile_deck};
use gpui::{App, Div, Hsla, Pixels, SharedString, Stateful, div, prelude::*, px, white};

pub const RADIUS: Pixels = px(10.);
const HEIGHT: Pixels = px(44.);
const TILE: Pixels = px(14.);
const TILE_X: Pixels = px(10.);
/// From the left of the row to its texts.
const TEXT_X: Pixels = px(37.);
const END: Pixels = px(12.);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Look {
    #[default]
    Plain,
    /// Under the pointer, in the sidebar.
    Hovered,
    /// The pane on screen, in the sidebar.
    Current,
    /// What Enter opens, in the popup.
    Selected,
}

struct Ink {
    title: Hsla,
    quiet: Hsla,
    reason: Hsla,
    /// Behind a message.
    card: Hsla,
}

impl Look {
    fn ink(self, cx: &App) -> Ink {
        let theme = Theme::get(cx);
        let (surfaces, palette) = (&theme.surfaces, &theme.palette);
        // White while it can be read, as on the Mac.
        let on = readable(white(), palette.accent_solid, 3.);
        match self {
            Self::Selected => Ink {
                title: on,
                quiet: on.opacity(0.85),
                reason: on,
                card: on.opacity(0.14),
            },
            _ => Ink {
                title: surfaces.text,
                quiet: surfaces.text_secondary,
                reason: palette.accent,
                card: surfaces.text.opacity(0.05),
            },
        }
    }

    fn fill(self, cx: &App) -> Option<Hsla> {
        let theme = Theme::get(cx);
        match self {
            Self::Plain => None,
            Self::Hovered => Some(theme.surfaces.tab_hover),
            Self::Current => Some(theme.surfaces.tab_selected),
            Self::Selected => Some(theme.palette.accent_solid),
        }
    }
}

/// The first group of a list has less space above it.
pub fn heading(group: &Group, is_first: bool, cx: &App) -> Div {
    let theme = Theme::get(cx);
    let dot = div().size(px(4.)).rounded_full().bg(theme.palette.danger);
    div()
        .flex()
        .flex_none()
        .items_end()
        .h(if is_first { px(26.) } else { px(35.) })
        .pb(px(9.))
        .px(TILE_X)
        .text_role(TextRole::Heading)
        .text_color(theme.surfaces.text_secondary)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .min_w_0()
                .child(fading_text(group.title.clone()))
                .children(group.is_urgent.then_some(dot)),
        )
}

pub fn row(entry: &Entry, look: Look, cx: &App) -> Stateful<Div> {
    let ink = look.ink(cx);
    let badge = entry.badge.map(|badge| badge_color(badge, cx));
    let title = fading_text(entry.title.text.clone());
    let title = match &entry.title.folder {
        Some(folder) => title.then(format!(" {folder}"), ink.quiet),
        None => title,
    };
    let muted = entry
        .muted
        .then(|| Icon::Muted.view(px(12.)).text_color(ink.quiet));
    let detail = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_role(TextRole::Detail)
        .text_color(ink.quiet)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(fading_text(entry.session_name.clone())),
        )
        .children(muted)
        .children(entry.age.clone());
    let texts = div()
        .flex()
        .flex_col()
        .justify_center()
        .h(HEIGHT)
        .text_role(TextRole::Row)
        .text_color(ink.title)
        .child(title)
        .child(detail);
    let message = entry
        .report
        .as_ref()
        .and_then(|report| message(report, &ink));
    let is_current = look == Look::Current;
    div()
        .id(SharedString::from(entry.pane.to_string()))
        .relative()
        .flex_none()
        .rounded(RADIUS)
        .when_some(look.fill(cx), |row, fill| row.bg(fill))
        .when(is_current, |row| {
            let edge = Theme::get(cx).surfaces.tab_selected_border;
            row.border_1().border_color(edge).m(px(-1.))
        })
        .child(
            div()
                .absolute()
                .left(TILE_X)
                .top((HEIGHT - TILE - px(2.)) / 2.)
                .child(tile_deck(&[entry.tile], TILE, badge, cx)),
        )
        .child(
            div()
                .pl(TEXT_X)
                .pr(END)
                .child(texts)
                .children(message.map(|message| message.mb(px(6.)))),
        )
}

/// What the program says: in a box under the reason when it needs the user, else in a capsule.
fn message(report: &Report, ink: &Ink) -> Option<Div> {
    if let Some(reason) = report.reason() {
        let text = report.message.clone();
        let card = div()
            .rounded(px(7.))
            .bg(ink.card)
            .px(px(8.))
            .py(px(5.))
            .text_role(TextRole::Detail)
            .text_color(ink.quiet)
            .child(
                div()
                    .text_role(TextRole::Heading)
                    .text_color(ink.reason)
                    .child(reason),
            )
            .children(text.map(|text| div().line_clamp(2).child(text)));
        return Some(card);
    }
    let progress = report.progress.filter(|_| report.kind == Kind::Working);
    let progress = progress.map(|progress| format!("{progress}%"));
    let text = match (progress, &report.message) {
        (Some(progress), Some(message)) => format!("{progress} · {message}").into(),
        (Some(progress), None) => progress.into(),
        (None, message) => message.clone()?,
    };
    let capsule = div()
        .h(px(19.))
        .max_w_full()
        .px(px(9.))
        .flex()
        .items_center()
        .rounded_full()
        .bg(ink.card)
        .text_role(TextRole::Detail)
        .text_color(ink.quiet)
        .child(div().min_w_0().child(fading_text(text)));
    Some(div().flex().child(capsule))
}

/// What the list says when it has no row.
pub fn nothing(is_filtered: bool, cx: &App) -> Div {
    let text = match is_filtered {
        true => "No Results",
        false => "No Activity",
    };
    div()
        .flex()
        .items_center()
        .justify_center()
        .h(px(56.))
        .text_role(TextRole::Row)
        .text_color(Theme::get(cx).surfaces.text_secondary)
        .child(text)
}
