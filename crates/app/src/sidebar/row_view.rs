//! One tab of the sidebar, and the heading of a session.

use super::Sidebar;
use super::mouse::Dragged;
use crate::core::Tab;
use crate::hosts::HostId;
use crate::tab_parts::{
    Ink, activity, close_button, deck, deck_extra, part, shown_shortcut, title_or_message,
};
use crate::workspace::Named;
use dinorex_ui::{
    AnimationStyle, Icon, Metrics, Motion, Settings, TextRole, Theme, Tooltip, Typography,
    fading_text, text_width, ui_font_size,
};
use gpui::{
    AnyElement, App, BoxShadow, Context, Div, ElementId, Hsla, MouseButton, MouseDownEvent, Pixels,
    SharedString, Stateful, Transformation, Window, black, div, prelude::*, px, radians,
};
use gpui_base::motion::transition;
use rex_client::{Session, SessionId};

const CLOSE: Pixels = px(20.);
/// What a heading has beside the name of its session: the chevron, the button and the gaps.
const AROUND_NAME: Pixels = px(56.);

pub struct RowState {
    pub selected: bool,
    pub picked: bool,
    pub hovered: bool,
    pub width: Pixels,
    /// Of a host that is not on screen.
    pub is_far: bool,
    /// The key that goes to it, while the modifiers before it are held.
    pub shortcut: Option<SharedString>,
}

pub struct HeadingState {
    /// The host of the session, when it is not on screen.
    pub far: Option<HostId>,
    pub collapsed: bool,
    pub hovered: bool,
}

/// The button at the end of a heading, while the pointer is on it.
pub(super) fn plus_button(
    id: ElementId,
    label: &'static str,
    share: f32,
    cx: &App,
) -> Stateful<Div> {
    let surfaces = Theme::get(cx).surfaces.clone();
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(20.))
        .rounded_full()
        .opacity(share)
        .hover(move |button| button.bg(surfaces.button_hover))
        .tooltip(Tooltip::new(label).build())
        .child(Icon::Plus.view(px(12.)).text_color(surfaces.text))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

pub(super) fn hover_share(
    key: &SharedString,
    hovered: bool,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    let policy = Motion::Hover.transition(AnimationStyle::Snappy);
    transition(
        part(key, "row-hover"),
        if hovered { 1. } else { 0. },
        policy,
        window,
        cx,
    )
}

impl Sidebar {
    pub fn tab_row(
        &self,
        session: &SessionId,
        tab: &Tab,
        state: RowState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let metrics = Metrics::get(cx);
        let hover = hover_share(&tab.key, state.hovered && !state.selected, window, cx);
        let named = Named::Tab(session.clone(), tab.id.clone());

        let surfaces = Theme::get(cx).surfaces.clone();
        let ink = Ink::of_tab(state.selected || state.picked, cx);
        let fill = div()
            .absolute()
            .size_full()
            .rounded(metrics.sidebar_row_height / 2.);
        let fill = if state.selected {
            let lift = BoxShadow::new(px(0.), px(1.), black().opacity(0.1)).blur_radius(px(2.));
            fill.bg(surfaces.tab_selected)
                .border_1()
                .border_color(surfaces.tab_selected_border)
                .when(!Theme::get(cx).dark, |fill| fill.shadow(vec![lift]))
        } else if state.picked {
            fill.bg(surfaces.tab_hover)
                .border_1()
                .border_color(surfaces.tab_selected_border)
        } else {
            fill.bg(surfaces.tab_hover.opacity(hover))
        };

        let icon = metrics.sidebar_icon;
        let icons = deck(tab, state.selected, icon, window, cx);
        let text_x = metrics.sidebar_title_x + deck_extra(tab, icon, cx);
        let asked = self.workspace.read(cx).asked_about(&named);
        let shortcut = shown_shortcut(part(&tab.key, "shortcut"), state.shortcut, window, cx);
        let has_shortcut = shortcut.is_some();
        let show_close = (state.hovered || asked.is_some()) && !has_shortcut;
        let working = if show_close || has_shortcut {
            None
        } else {
            activity(tab, ink.text)
        };
        let text_end = match show_close || working.is_some() || has_shortcut {
            true => CLOSE + px(8.),
            false => px(10.),
        };
        let room = (state.width - text_x - text_end).max(px(0.));
        let text = title_or_message(tab, ink, room, cx);
        let end = div()
            .absolute()
            .right(px(5.))
            .top((metrics.sidebar_row_height - CLOSE) / 2.)
            .size(CLOSE)
            .flex()
            .items_center()
            .justify_center();
        let end = match show_close {
            true => end
                .child(self.close_tab(&named, &tab.key, ink.text, cx))
                .children(asked.map(|target| target.mark())),
            false => end.children(working),
        };

        let row = div()
            .id(part(&tab.key, "row"))
            .relative()
            .size_full()
            .when(state.hovered && !state.is_far, |row| {
                row.child(self.workspace.read(cx).openers.card.mark())
            })
            .child(fill)
            .child(
                div()
                    .absolute()
                    .left(px(9.5))
                    .top((metrics.sidebar_row_height - icon - px(2.)) / 2.)
                    .child(icons),
            )
            .child(
                div()
                    .absolute()
                    .left(text_x)
                    .right(text_end)
                    .top((metrics.sidebar_row_height - px(18.)) / 2.)
                    .text_role(TextRole::Row)
                    .text_size(ui_font_size(Settings::get(cx).sidebar_text_size.into()))
                    .text_color(ink.text)
                    .child(text),
            )
            .child(end.children(shortcut))
            .on_hover(self.follow_tab(&tab.key, state.is_far, named.clone(), cx));
        let (press, menu) = (named.clone(), named.clone());
        row.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event, window, cx| {
                this.press(Dragged::Tab, press.clone(), event, window, cx)
            }),
        )
        .on_mouse_down(
            MouseButton::Middle,
            cx.listener(move |this, _, window, cx| this.close(&named, window, cx)),
        )
        .on_mouse_down(MouseButton::Right, self.open_menu(menu))
        .into_any_element()
    }

    fn close_tab(
        &self,
        named: &Named,
        key: &SharedString,
        color: Hsla,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let named = named.clone();
        close_button(&self.workspace, part(key, "close-row"), CLOSE, color, cx)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| this.close(&named, window, cx)))
    }

    pub fn heading(
        &self,
        session: &Session,
        key: &SharedString,
        HeadingState {
            far,
            collapsed,
            hovered,
        }: HeadingState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hover = hover_share(key, hovered, window, cx);
        let policy = Motion::Chevron.transition(Settings::get(cx).animation);
        let turned = transition(
            part(key, "chevron"),
            if collapsed { 1. } else { 0. },
            policy,
            window,
            cx,
        );
        let named = Named::Session(session.id.clone());
        let asked = self.workspace.read(cx).asked_about(&named);

        let surfaces = Theme::get(cx).surfaces.clone();
        let color = surfaces.text.opacity(0.5 + 0.2 * hover);
        let turn = Transformation::rotate(radians(-std::f32::consts::FRAC_PI_2 * turned));
        let id = session.id.clone();
        let heading = div()
            .id(part(key, "heading"))
            .size_full()
            .flex()
            .items_center()
            .gap(px(4.))
            .pl(px(9.5))
            .pr(px(4.))
            .pb(px(3.))
            .text_role(TextRole::Heading)
            .text_color(color)
            .child(
                div()
                    .flex_shrink_1()
                    .min_w_0()
                    .relative()
                    .child(fading_text(session.label.clone()))
                    .children(asked.map(|target| target.mark())),
            )
            .child(
                Icon::ChevronDown
                    .view(px(10.))
                    .text_color(color.opacity(hover.max(turned.min(1.))))
                    .with_transformation(turn),
            )
            .on_hover(self.follow_hover(key, cx));
        let room = Settings::get(cx).sidebar_width - Metrics::get(cx).sidebar_inset * 2.;
        let full_name: SharedString = session.label.clone().into();
        let is_cut = text_width(&full_name, TextRole::Heading, window) > room - AROUND_NAME;
        let full_name = Tooltip::new(full_name).build();
        let heading = heading.when(is_cut, |heading| heading.tooltip(full_name));
        let press = named.clone();
        let (folds, plus, pressed) = (key.clone(), far.clone(), far.clone());
        heading
            .when_some(far, |heading, host| {
                heading.capture_any_mouse_down(cx.listener(
                    move |this, event: &MouseDownEvent, window, cx| {
                        if event.button == MouseButton::Right {
                            this.enter_host(&host, window, cx);
                        }
                    },
                ))
            })
            .child(div().flex_1())
            .child(
                plus_button(part(key, "new-tab"), "New Tab", hover, cx).on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.workspace.update(cx, |workspace, cx| {
                            if let Some(host) = &plus
                                && !workspace.enter_host(host, window, cx)
                            {
                                return;
                            }
                            workspace.set_collapsed(&id, false, cx);
                            workspace.new_tab(&id, cx);
                        });
                    },
                )),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    if let Some(host) = &pressed {
                        // To look at what a host has does not go there.
                        if event.click_count == 1 {
                            return this.workspace.update(cx, |workspace, cx| {
                                workspace.toggle_collapsed(&folds, cx)
                            });
                        }
                        this.enter_host(host, window, cx);
                    }
                    this.press(Dragged::Session, press.clone(), event, window, cx)
                }),
            )
            .on_mouse_down(MouseButton::Right, self.open_menu(named))
            .into_any_element()
    }

    /// The same for a tab, that has a card.
    fn follow_tab(
        &self,
        key: &SharedString,
        is_far: bool,
        about: Named,
        cx: &Context<Self>,
    ) -> impl Fn(&bool, &mut Window, &mut App) + 'static + use<> {
        let hover = self.follow_hover(key, cx);
        let workspace = self.workspace.clone();
        move |hovered, window, cx| {
            hover(hovered, window, cx);
            workspace.update(cx, |workspace, cx| match hovered {
                _ if is_far => {}
                true => workspace.hover_about(about.clone(), cx),
                false => workspace.leave_card(cx),
            });
        }
    }

    pub(super) fn follow_hover(
        &self,
        key: &SharedString,
        cx: &Context<Self>,
    ) -> impl Fn(&bool, &mut Window, &mut App) + 'static + use<> {
        let (sidebar, key) = (cx.entity(), key.clone());
        move |hovered, _, cx| {
            sidebar.update(cx, |this, cx| {
                if *hovered {
                    this.hovered = Some(key.clone());
                } else if this.hovered.as_ref() == Some(&key) {
                    this.hovered = None;
                }
                cx.notify();
            })
        }
    }

    pub(super) fn open_menu(
        &self,
        about: Named,
    ) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static + use<> {
        let workspace = self.workspace.clone();
        move |event, window, cx| {
            cx.stop_propagation();
            let (about, at) = (about.clone(), event.position);
            workspace.update(cx, |workspace, cx| {
                workspace.open_menu(about, at, window, cx)
            });
        }
    }
}
