//! The parts of a tab that are the same in the bar and in the sidebar.

use crate::core::{Activity, Badge, Tab};
use dinorex_ui::{
    FadingText, Icon, Motion, Settings, Theme, Tile, Tooltip, deck_width, fading_text, keycap,
    marquee, tile_deck, working,
};
use gpui::{
    AnyElement, App, Div, ElementId, Hsla, Pixels, SharedString, Stateful, Window, div, prelude::*,
    px,
};
use gpui_base::motion::transition;

/// The colors of the text of a tab.
#[derive(Clone, Copy)]
pub struct Ink {
    pub text: Hsla,
    pub quiet: Hsla,
}

impl Ink {
    pub fn of_tab(selected: bool, cx: &App) -> Self {
        let surfaces = &Theme::get(cx).surfaces;
        Self {
            text: match selected {
                true => surfaces.text,
                false => surfaces.text.opacity(0.78),
            },
            quiet: surfaces.text_secondary,
        }
    }
}

/// The id of a part of a tab, for its animations.
pub fn part(key: &SharedString, name: &'static str) -> ElementId {
    (ElementId::from(key.clone()), name).into()
}

fn tiles<'a>(tab: &'a Tab, cx: &App) -> &'a [Tile] {
    let most = Settings::get(cx).tab_icon_count.max(1);
    &tab.tiles[..tab.tiles.len().min(most)]
}

pub fn deck(tab: &Tab, size: Pixels, cx: &App) -> Div {
    let palette = &Theme::get(cx).palette;
    let badge = tab.badge.map(|badge| match badge {
        // One color for all that waits for a look, as in the Mac app.
        Badge::Blocked | Badge::Done => palette.accent,
        Badge::Error => palette.danger,
    });
    tile_deck(tiles(tab, cx), size, badge, cx)
}

/// How much wider the icons are than the first one.
pub fn deck_extra(tab: &Tab, size: Pixels, cx: &App) -> Pixels {
    deck_width(tiles(tab, cx).len(), size) - deck_width(1, size)
}

pub fn title(tab: &Tab, ink: Ink) -> FadingText {
    let title = fading_text(tab.title.text.clone());
    match &tab.title.folder {
        Some(folder) => title.then(format!(" {folder}"), ink.quiet),
        None => title,
    }
}

/// The title, or what a blocked program asks.
pub fn title_or_message(tab: &Tab, ink: Ink, width: Pixels, cx: &App) -> AnyElement {
    match &tab.message {
        Some(message) if Settings::get(cx).scroll_blocked_message => {
            marquee(part(&tab.key, "message"), message.clone(), width).into_any_element()
        }
        _ => title(tab, ink).into_any_element(),
    }
}

pub fn activity(tab: &Tab, color: Hsla) -> Option<AnyElement> {
    let progress = match tab.activity {
        Activity::None => return None,
        Activity::Working => None,
        Activity::Progress(progress) => Some(progress),
    };
    Some(working(part(&tab.key, "working"), progress, color).into_any_element())
}

/// The round cross that closes a tab.
/// The key that goes to a tab. It fades in at the end of the tab.
pub fn shown_shortcut(
    id: ElementId,
    keys: Option<SharedString>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let target = if keys.is_some() { 1. } else { 0. };
    let policy = Motion::Shortcut.transition(Settings::get(cx).animation);
    let shown = transition(id, target, policy, window, cx);
    Some(
        keycap(keys?, cx)
            .mr(px(6.))
            .opacity(shown)
            .into_any_element(),
    )
}

pub fn close_button(id: ElementId, size: Pixels, color: Hsla, cx: &App) -> Stateful<Div> {
    let hover = Theme::get(cx).surfaces.button_hover;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(size)
        .rounded_full()
        .hover(|button| button.bg(hover))
        .tooltip(
            Tooltip::new("Close Tab")
                .shortcut(crate::actions::shortcut("client.tab.close", cx))
                .build(),
        )
        .child(Icon::Close.view(px(10.)).text_color(color))
}
