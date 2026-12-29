//! The parts of a tab that are the same in the bar and in the sidebar.

use crate::core::{Activity, Badge, Tab};
use crate::workspace::Workspace;
use dinorex_ui::{
    BarButton, FadingText, Icon, IconColors, Motion, Settings, Theme, Tooltip, deck_width,
    fading_text, hop, keycap, marquee, tile_deck, working,
};
use gpui::{
    AnyElement, App, Div, ElementId, Entity, Hsla, MouseButton, MouseDownEvent, Pixels,
    SharedString, Stateful, Window, div, prelude::*, px,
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

fn tile_count(tab: &Tab, cx: &App) -> usize {
    tab.tiles.len().min(Settings::get(cx).tab_icon_count)
}

/// How many of the icons of a tab keep their colors. The active pane is the first.
fn in_color(colors: IconColors, selected: bool) -> usize {
    match colors {
        IconColors::Always => usize::MAX,
        IconColors::ActiveTab if selected => usize::MAX,
        IconColors::ActivePane if selected => 1,
        _ => 0,
    }
}

/// One color for all that waits for a look, as in the Mac app.
pub fn badge_color(badge: Badge, cx: &App) -> Hsla {
    let palette = &Theme::get(cx).palette;
    match badge {
        Badge::Blocked | Badge::Done | Badge::Unread => palette.accent,
        Badge::Failed => palette.danger,
    }
}

/// The icons of a tab. They jump while its program needs the user.
pub fn deck(tab: &Tab, selected: bool, size: Pixels, window: &mut Window, cx: &mut App) -> Div {
    let jumps = tab.needs_user() && Settings::get(cx).scroll_blocked_message;
    let height = match jumps {
        true => hop(part(&tab.key, "hop"), window, cx),
        false => px(0.),
    };
    still_deck(tab, selected, size, cx).bottom(height)
}

pub fn still_deck(tab: &Tab, selected: bool, size: Pixels, cx: &App) -> Div {
    let badge = tab.badge.map(|badge| badge_color(badge, cx));
    let in_color = in_color(Settings::get(cx).tab_icon_colors, selected);
    let theme = Theme::get(cx);
    let tiles = tab.tiles.iter().take(tile_count(tab, cx)).enumerate();
    let tiles = tiles.map(|(index, tile)| match index < in_color {
        true => *tile,
        false => tile.grey(theme),
    });
    tile_deck(&tiles.collect::<Vec<_>>(), size, badge, cx)
}

/// How much wider the icons are than a single one.
pub fn deck_extra(tab: &Tab, size: Pixels, cx: &App) -> Pixels {
    /// What a dot without an icon takes, with the space after it.
    const DOT_ALONE: Pixels = px(12.);
    let width = match tile_count(tab, cx) {
        0 if tab.badge.is_some() => DOT_ALONE,
        // The title goes where the icon was, and a little further from the edge.
        0 => px(-4.),
        count => deck_width(count, size),
    };
    width - deck_width(1, size)
}

pub fn title(tab: &Tab, ink: Ink) -> FadingText {
    let title = fading_text(tab.title.text.clone());
    match &tab.title.folder {
        Some(folder) => title.then(format!(" {folder}"), ink.quiet),
        None => title,
    }
}

/// The title, or what a program that needs the user says.
pub fn title_or_message(tab: &Tab, ink: Ink, width: Pixels, cx: &App) -> AnyElement {
    match &tab.message {
        Some(message) if Settings::get(cx).scroll_blocked_message => {
            marquee(part(&tab.key, "message"), message.clone(), width).into_any_element()
        }
        _ => title(tab, ink).into_any_element(),
    }
}

/// At the end of a tab: a program works, or the tab is muted.
pub fn activity(tab: &Tab, color: Hsla) -> Option<AnyElement> {
    if tab.muted {
        let speaker = Icon::Muted.view(px(13.)).text_color(color.opacity(0.6));
        return Some(speaker.into_any_element());
    }
    let progress = match tab.activity {
        Activity::None => return None,
        Activity::Working => None,
        Activity::Progress(progress) => Some(progress),
    };
    Some(working(part(&tab.key, "working"), progress, color).into_any_element())
}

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

/// A button beside the tabs, that a right click can hide.
pub fn hideable(
    button: BarButton,
    view: impl IntoElement,
    workspace: &Entity<Workspace>,
    cx: &App,
) -> Option<Div> {
    let workspace = workspace.clone();
    let view = div().relative().child(view).on_mouse_down(
        MouseButton::Right,
        move |event: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            workspace.update(cx, |workspace, cx| {
                const SETTING: &str = "interface.toolbar.hidden_buttons";
                workspace.open_button_menu(SETTING, button.name(), event.position, window, cx)
            });
        },
    );
    Settings::get(cx).shows_bar_button(button).then_some(view)
}

/// The round cross that closes a tab. It has a label: the card of the tab makes room for it.
pub fn close_button(
    workspace: &Entity<Workspace>,
    id: ElementId,
    size: Pixels,
    color: Hsla,
    cx: &App,
) -> Stateful<Div> {
    let workspace = workspace.clone();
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
        .on_hover(move |hovered, _, cx| {
            if *hovered {
                workspace.update(cx, |workspace, cx| workspace.close_card_now(cx))
            }
        })
        .child(Icon::Close.view(px(10.)).text_color(color))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icons_that_keep_their_colors() {
        let counts = |colors| [true, false].map(|selected| in_color(colors, selected).min(3));
        assert_eq!(counts(IconColors::Always), [3, 3]);
        assert_eq!(counts(IconColors::ActiveTab), [3, 0]);
        assert_eq!(counts(IconColors::ActivePane), [1, 0]);
        assert_eq!(counts(IconColors::Never), [0, 0]);
    }
}
