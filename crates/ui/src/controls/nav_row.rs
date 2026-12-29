//! A page in the list beside the settings.

use super::focus_ring;
use crate::{Glyph, TextRole, Theme, Tooltip, Typography};
use gpui::{
    App, ClickEvent, ElementId, FontWeight, IntoElement, ParentElement, RenderOnce, SharedString,
    Styled, Window, div, prelude::*, px, rgb, white,
};

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// `color` is the one of the tile behind the icon, `0xRRGGBB`.
pub fn nav_row(
    id: impl Into<ElementId>,
    icon: Glyph,
    color: u32,
    label: impl Into<SharedString>,
) -> NavRow {
    NavRow {
        id: id.into(),
        icon,
        color,
        label: label.into(),
        about: None,
        tooltip: None,
        selected: false,
        on_click: None,
    }
}

#[derive(IntoElement)]
pub struct NavRow {
    id: ElementId,
    icon: Glyph,
    color: u32,
    label: SharedString,
    about: Option<SharedString>,
    tooltip: Option<SharedString>,
    selected: bool,
    on_click: Option<OnClick>,
}

impl NavRow {
    /// A small line under the label.
    pub fn about(mut self, about: Option<impl Into<SharedString>>) -> Self {
        self.about = about.map(Into::into);
        self
    }

    /// For a row without its label.
    pub fn tooltip(mut self, tooltip: Option<impl Into<SharedString>>) -> Self {
        self.tooltip = tooltip.map(Into::into);
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(f));
        self
    }
}

impl RenderOnce for NavRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let surfaces = &Theme::get(cx).surfaces;
        let (text, quiet) = (surfaces.text, surfaces.text_secondary);
        let tile = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(20.))
            .rounded(px(5.))
            .bg(rgb(self.color))
            .child(self.icon.view(px(13.)).text_color(white()));
        let height = match self.about {
            Some(_) => px(42.),
            None => px(32.),
        };
        let about = self.about.map(|about| {
            div()
                .text_role(TextRole::Caption)
                .font_weight(FontWeight::NORMAL)
                .text_color(quiet)
                .child(about)
        });
        div()
            .id(self.id)
            .flex()
            .items_center()
            .gap(px(8.))
            .h(height)
            .px(px(6.))
            .rounded(px(8.))
            .text_role(TextRole::Row)
            .text_color(text)
            // Tab stops once in the list, and the arrows go through it.
            .when(self.selected, |row| {
                row.tab_index(0)
                    .focus_visible(|row| row.shadow(focus_ring(cx)))
            })
            .map(|row| match self.selected {
                true => row.bg(text.opacity(0.08)).font_weight(FontWeight::SEMIBOLD),
                false => row.hover(|row| row.bg(text.opacity(0.04))),
            })
            .when_some(self.tooltip, |row, tooltip| {
                row.tooltip(Tooltip::new(tooltip).build())
            })
            .when_some(self.on_click, |row, on_click| row.on_click(on_click))
            .child(tile)
            .child(div().truncate().child(self.label).children(about))
    }
}
