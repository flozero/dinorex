//! One tab of the bar.

use super::TabBar;
use super::layout::{shows_dots, shows_icon};
use crate::core::Tab;
use crate::tab_parts::{
    Ink, activity, close_button, deck, deck_extra, part, shown_shortcut, still_deck,
    title_or_message,
};
use crate::workspace::{Named, Workspace};
use dinorex_ui::{AnimationStyle, Metrics, Motion, TextRole, Theme, Typography, scaled};
use gpui::{
    AnyElement, App, Entity, MouseButton, MouseDownEvent, Pixels, SharedString, Window, black, div,
    prelude::*, px,
};
use gpui_base::motion::transition;
use rex_client::SessionId;

/// From the edge of the tab to its icon, and to its text on the right.
const ICON_X: Pixels = px(10.5);
const TEXT_END: Pixels = px(12.);
const CLOSE: Pixels = px(22.);

pub struct TabView<'a> {
    pub tab: &'a Tab,
    pub session: &'a SessionId,
    pub index: usize,
    pub width: Pixels,
    pub selected: bool,
    /// Picked with others.
    pub picked: bool,
    pub hovered: bool,
    pub dragged: bool,
    /// The key that goes to it, while the modifiers before it are held.
    pub shortcut: Option<SharedString>,
    /// A line on the left, between this tab and the one before.
    pub divider: bool,
}

impl TabView<'_> {
    pub fn render(
        self,
        bar: &Entity<TabBar>,
        workspace: &Entity<Workspace>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let metrics = Metrics::get(cx);
        let key = &self.tab.key;
        let fade = |shown: bool, name, window: &mut Window, cx: &mut App| {
            let target = if shown { 1. } else { 0. };
            let policy = Motion::Hover.transition(AnimationStyle::Snappy);
            transition(part(key, name), target, policy, window, cx)
        };
        let hover = fade(self.hovered && !self.selected, "hover", window, cx);
        let shortcut = part(key, "shortcut");
        let shortcut = shown_shortcut(shortcut, self.shortcut.clone(), window, cx);
        let divider = fade(self.divider, "divider", window, cx);
        let named = Named::Tab(self.session.clone(), self.tab.id.clone());

        let surfaces = Theme::get(cx).surfaces.clone();
        let ink = Ink::of_tab(self.selected || self.picked, cx);
        let rounded = metrics.tab_height / 2.;
        let fill = div().absolute().size_full().rounded(rounded);
        let fill = if self.selected {
            fill.bg(surfaces.tab_selected)
                .border_1()
                .border_color(surfaces.tab_selected_border)
        } else if self.picked {
            fill.bg(surfaces.tab_hover)
                .border_1()
                .border_color(surfaces.tab_selected_border)
        } else {
            fill.bg(surfaces.tab_hover.opacity(hover))
        };
        let line = div()
            .absolute()
            .left(px(-1.))
            .top((metrics.tab_height - px(18.)) / 2.)
            .w(px(1.))
            .h(px(18.))
            .bg(surfaces.tab_divider.opacity(divider));

        let icon = shows_icon(self.width);
        let icons = deck(self.tab, self.selected, metrics.tab_icon, window, cx);
        let text_x = match icon {
            true => {
                px(41.5) - (px(16.) - metrics.tab_icon) * 1.3
                    + deck_extra(self.tab, metrics.tab_icon, cx)
            }
            false => TEXT_END,
        };
        // The cross and the dots take the same place.
        let asked = workspace.read(cx).asked_about(&named);
        let has_shortcut = shortcut.is_some();
        let show_close = (self.hovered || asked.is_some()) && !self.dragged && !has_shortcut;
        let dots = match shows_dots(self.width) && !show_close && !has_shortcut {
            true => activity(self.tab, ink.text),
            false => None,
        };
        let text_end = match show_close || dots.is_some() || has_shortcut {
            true => CLOSE + px(8.),
            false => TEXT_END,
        };
        let room = (self.width - text_x - text_end).max(px(0.));
        let text = title_or_message(self.tab, ink, room, cx);
        let end = div()
            .absolute()
            .right(px(4.))
            .top((metrics.tab_height - CLOSE) / 2.)
            .size(CLOSE)
            .flex()
            .items_center()
            .justify_center();
        let end = match (show_close, dots) {
            (true, _) => end
                .child(self.close(bar, workspace, ink, cx))
                .children(asked.map(|target| target.mark())),
            (false, dots) => end.children(dots),
        };

        let tab = div()
            .id(part(key, "tab"))
            .group(SharedString::new_static("tab"))
            .relative()
            .size_full()
            .child(line)
            .when(self.hovered, |tab| {
                tab.child(workspace.read(cx).openers.card.mark())
            })
            .child(fill)
            .when(icon, |tab| {
                tab.child(
                    div()
                        .absolute()
                        .left(ICON_X)
                        .top((metrics.tab_height - metrics.tab_icon - px(2.)) / 2.)
                        .child(icons),
                )
            })
            .child(
                div()
                    .absolute()
                    .left(text_x)
                    .right(text_end)
                    .top((metrics.tab_height - px(18.)) / 2.)
                    .text_role(TextRole::Row)
                    .text_color(ink.text)
                    .child(text),
            )
            .child(end.children(shortcut));
        self.listen(tab, bar)
            .when(self.dragged, |tab| {
                tab.rounded(rounded).shadow(vec![
                    gpui::BoxShadow::new(px(0.), px(2.), black().opacity(0.25)).blur_radius(px(5.)),
                ])
            })
            .into_any_element()
    }

    fn close(
        &self,
        bar: &Entity<TabBar>,
        workspace: &Entity<Workspace>,
        ink: Ink,
        cx: &App,
    ) -> impl IntoElement {
        let (bar, index) = (bar.clone(), self.index);
        close_button(workspace, part(&self.tab.key, "close"), CLOSE, ink.text, cx)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, window, cx| {
                bar.update(cx, |bar, cx| bar.close_with_mouse(index, window, cx))
            })
    }

    fn listen<E: StatefulInteractiveElement>(&self, tab: E, bar: &Entity<TabBar>) -> E {
        let (index, key) = (self.index, self.tab.key.clone());
        let named = Named::Tab(self.session.clone(), self.tab.id.clone());
        let hover = bar.clone();
        let tab = tab.on_hover(move |hovered, _, cx| {
            hover.update(cx, |bar, cx| bar.hover(&key, *hovered, cx));
        });
        let (press, middle, menu) = (bar.clone(), bar.clone(), bar.clone());
        tab.on_mouse_down(MouseButton::Left, move |event, window, cx| {
            cx.stop_propagation();
            press.update(cx, |bar, cx| bar.press(index, event, window, cx));
        })
        .on_mouse_down(MouseButton::Middle, move |_, window, cx| {
            middle.update(cx, |bar, cx| bar.close_with_mouse(index, window, cx));
        })
        .on_mouse_down(
            MouseButton::Right,
            move |event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                let (named, at) = (named.clone(), event.position);
                let workspace = menu.read(cx).workspace().clone();
                workspace.update(cx, |workspace, cx| {
                    workspace.open_menu(named, at, window, cx)
                });
            },
        )
    }
}

/// A tab of the session that has just left the bar: only its picture, that goes away.
pub fn leaving_tab(tab: &Tab, selected: bool, progress: f32, cx: &App) -> AnyElement {
    let metrics = Metrics::get(cx);
    let ink = Ink::of_tab(selected, cx);
    let row = div()
        .size_full()
        .flex()
        .items_center()
        .gap(px(8.))
        .pl(ICON_X)
        .pr(TEXT_END)
        .text_role(TextRole::Row)
        .text_color(ink.text)
        .child(still_deck(tab, selected, metrics.tab_icon, cx))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(crate::tab_parts::title(tab, ink)),
        );
    scaled(row, 1., 1. - progress).into_any_element()
}
