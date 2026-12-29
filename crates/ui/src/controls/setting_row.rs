//! A row of a card: the name of a setting, and its control on the right.

use super::marked_text;
use crate::{Icon, TextRole, Theme, Tooltip, Typography};
use gpui::{
    AnyElement, App, ClickEvent, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    RenderOnce, SharedString, Styled, Window, div, prelude::*, px,
};

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type OnMenu = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;

pub fn setting_row(title: impl Into<SharedString>) -> SettingRow {
    SettingRow {
        title: title.into(),
        about: None,
        control: None,
        below: None,
        search: SharedString::default(),
        on_reset: None,
        is_highlighted: false,
        on_open: None,
        on_menu: None,
    }
}

#[derive(IntoElement)]
pub struct SettingRow {
    title: SharedString,
    about: Option<SharedString>,
    control: Option<AnyElement>,
    below: Option<AnyElement>,
    search: SharedString,
    on_reset: Option<OnClick>,
    is_highlighted: bool,
    on_open: Option<OnClick>,
    on_menu: Option<OnMenu>,
}

impl SettingRow {
    /// A second line, smaller. Nothing for an empty text.
    pub fn about(mut self, about: impl Into<SharedString>) -> Self {
        self.about = Some(about.into()).filter(|about| !about.is_empty());
        self
    }

    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.control = Some(control.into_any_element());
        self
    }

    /// Something as wide as the row, under it.
    pub fn below(mut self, below: impl IntoElement) -> Self {
        self.below = Some(below.into_any_element());
        self
    }

    /// Marks these words in the texts.
    pub fn search(mut self, search: impl Into<SharedString>) -> Self {
        self.search = search.into();
        self
    }

    /// For a value that is not the default: a dot says it, and a button puts the default back.
    pub fn on_reset(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_reset = Some(Box::new(f));
        self
    }

    /// Shows which row the user was looking for.
    pub fn highlighted(mut self, is_highlighted: bool) -> Self {
        self.is_highlighted = is_highlighted;
        self
    }

    /// The whole row opens another page.
    pub fn on_open(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Box::new(f));
        self
    }

    /// A right click.
    pub fn on_menu(mut self, f: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_menu = Some(Box::new(f));
        self
    }
}

impl RenderOnce for SettingRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::get(cx);
        let surfaces = &theme.surfaces;
        let (text, quiet) = (surfaces.text, surfaces.text_secondary);
        let ring = super::focus_ring(cx);
        let group = SharedString::from(format!("row {}", self.title));
        let about = self.about.map(|about| {
            div()
                .text_role(TextRole::Caption)
                .text_color(quiet)
                .child(marked_text(about, &self.search, cx))
        });
        let changed = self.on_reset.map(|on_reset| {
            let dot = div()
                .size(px(5.))
                .rounded(px(2.5))
                .bg(theme.palette.accent_solid);
            let reset = div()
                .id("reset")
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(18.))
                .rounded(px(9.))
                .tab_index(0)
                .opacity(0.)
                .group_hover(group.clone(), |button| button.opacity(1.))
                .focus_visible(|button| button.opacity(1.).shadow(ring.clone()))
                .hover(|button| button.bg(surfaces.button_hover))
                .tooltip(Tooltip::new("Reset to Default").build())
                .on_click(on_reset)
                .child(Icon::Reset.view(px(12.)).text_color(quiet));
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(dot)
                .child(reset)
        });
        let title = div()
            .flex()
            .items_center()
            .gap(px(7.))
            .text_role(TextRole::Row)
            .child(marked_text(self.title, &self.search, cx))
            .children(changed);
        let texts = div().flex_1().min_w_0().child(title).children(about);
        let arrow = self.on_open.is_some().then(|| {
            let arrow = Icon::ChevronRight.view(px(13.));
            arrow.text_color(quiet)
        });
        let row = div()
            .flex()
            .items_center()
            .gap(px(16.))
            .min_h(px(38.))
            .py(px(6.))
            .child(texts)
            .children(self.control.map(|control| div().flex_none().child(control)))
            .children(arrow);
        let below = self.below.map(|below| div().pb(px(10.)).child(below));
        div()
            .id(group.clone())
            .group(group)
            .px(px(10.))
            .text_color(text)
            .when(self.is_highlighted, |row| {
                row.rounded(px(8.))
                    .bg(theme.palette.accent_solid.opacity(0.18))
            })
            .when_some(self.on_open, |row, on_open| {
                row.rounded(px(8.))
                    .tab_index(0)
                    .focus_visible(|row| row.shadow(ring))
                    .on_click(on_open)
            })
            .when_some(self.on_menu, |row, on_menu| {
                row.on_mouse_down(MouseButton::Right, on_menu)
            })
            .child(row)
            .children(below)
    }
}
