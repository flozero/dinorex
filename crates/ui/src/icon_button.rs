//! A round button with one icon.

use crate::controls::focus_ring;
use crate::{AnimationStyle, Icon, Metrics, Motion, Theme, Tooltip};
use gpui::{
    App, ClickEvent, Div, ElementId, Hsla, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, RenderOnce, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_base::motion::transition;

const DOT: Pixels = px(6.);

/// The small dot that says that something waits for the user.
pub fn attention_dot(cx: &App) -> Div {
    let accent = Theme::get(cx).palette.accent;
    div().flex_none().size(DOT).rounded_full().bg(accent)
}

#[derive(Clone, Copy, PartialEq)]
enum Place {
    Bar,
    Sidebar,
    PaneHeader,
    Page,
}

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// A button of the toolbar: 34 wide with an icon of 16.
pub fn icon_button(id: impl Into<ElementId>, icon: Icon) -> IconButton {
    IconButton {
        id: id.into(),
        icon,
        place: Place::Bar,
        ink: None,
        active: false,
        accent: false,
        disabled: false,
        dot: false,
        tooltip: None,
        on_click: None,
    }
}

#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    icon: Icon,
    place: Place,
    ink: Option<Hsla>,
    active: bool,
    accent: bool,
    disabled: bool,
    dot: bool,
    tooltip: Option<Tooltip>,
    on_click: Option<OnClick>,
}

impl IconButton {
    /// The button above and below the list of the sidebar.
    pub fn sidebar(mut self) -> Self {
        self.place = Place::Sidebar;
        self
    }

    /// The smaller, quieter button of pane headers.
    pub fn pane_header(mut self) -> Self {
        self.place = Place::PaneHeader;
        self
    }

    /// As small, beside the controls of a page. Tab reaches it.
    pub fn page(mut self) -> Self {
        self.place = Place::Page;
        self
    }

    /// Another color than the one of its place.
    pub fn ink(mut self, ink: Hsla) -> Self {
        self.ink = Some(ink);
        self
    }

    /// Whether what the button opens is open.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Whether what the button does is done, and a click undoes it.
    pub fn accent(mut self, accent: bool) -> Self {
        self.accent = accent;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// A dot on the icon: something behind the button waits for the user.
    pub fn dot(mut self, dot: bool) -> Self {
        self.dot = dot;
        self
    }

    pub fn tooltip(mut self, tooltip: Tooltip) -> Self {
        self.tooltip = Some(tooltip);
        self
    }

    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(f));
        self
    }
}

impl RenderOnce for IconButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // `rest_opacity` is the icon's while the pointer is away.
        let (size, icon_size, rest_opacity, motion) = match self.place {
            Place::Bar => (Metrics::get(cx).bar_button, px(16.), 1., Motion::Hover),
            Place::Sidebar => (Metrics::get(cx).sidebar_button, px(15.), 1., Motion::Hover),
            // Drawn at 14, these icons are as large as the Mac's at 11.
            Place::PaneHeader | Place::Page => (px(22.), px(14.), 0.7, Motion::PaneHeaderButton),
        };
        let hover_id = ElementId::from((self.id.clone(), "hover"));
        let hovered = window.use_keyed_state(hover_id, cx, |_, _| false);
        let is_hovered = *hovered.read(cx) && !self.disabled;
        let hover = transition(
            (self.id.clone(), "fill"),
            if is_hovered { 1. } else { 0. },
            // A fade: the animation style does not change it.
            motion.transition(AnimationStyle::Snappy),
            window,
            cx,
        );

        let theme = Theme::get(cx);
        let color = match (self.active, self.place) {
            _ if self.accent => theme.palette.accent,
            (true, _) => theme.surfaces.text,
            _ if self.ink.is_some() => self.ink.unwrap_or_default(),
            (false, Place::Bar | Place::Sidebar | Place::Page) => theme.surfaces.bar_icon,
            (false, Place::PaneHeader) => theme.palette.content_secondary,
        };
        let icon_opacity = match self.disabled {
            true => 0.175,
            false if self.accent => 1.,
            false => rest_opacity + (1. - rest_opacity) * hover,
        };
        let fill = match self.active {
            true => theme.surfaces.button_active,
            false if self.accent => theme.palette.accent.opacity(0.14 + 0.08 * hover),
            false => theme.surfaces.button_hover.opacity(hover),
        };

        // At the top right of the icon.
        let corner = (size - icon_size) / 2. - DOT / 2.;
        let dot = attention_dot(cx).absolute().top(corner).right(corner);
        div()
            .id(self.id)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(size)
            .rounded(size / 2.)
            .bg(fill)
            .when(self.place == Place::Page && !self.disabled, |button| {
                button
                    .tab_index(0)
                    .focus_visible(|button| button.shadow(focus_ring(cx)))
            })
            .child(
                self.icon
                    .view(icon_size)
                    .text_color(color.opacity(icon_opacity)),
            )
            .children(self.dot.then_some(dot))
            .on_hover(move |is_hovered, _, cx| {
                hovered.update(cx, |hovered, cx| {
                    *hovered = *is_hovered;
                    cx.notify();
                })
            })
            // The toolbar around the button moves the window.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when_some(self.tooltip, |button, tooltip| {
                button.tooltip(tooltip.build())
            })
            .when(!self.disabled, |button| {
                button.when_some(self.on_click, |button, on_click| button.on_click(on_click))
            })
    }
}
