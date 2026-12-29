//! How a picker is drawn: the field, the visible rows and the footer.

use super::control::CONFIRM_KEYS;
use super::list::Content;
use super::sizes::{BOTTOM_MARGIN, SIDE_MARGIN};
use super::state::{PageState, Reveal};
use super::{Kind, Mode, Picker, Sizes, keys};
use crate::{
    Elevation, Icon, ShowBar, TextRole, Theme, Typography, fading_text, keycap, popup, scroll_bar,
    text_field, text_width, working,
};
use gpui::{
    Context, Div, IntoElement, MouseButton, MouseMoveEvent, Pixels, Render, SharedString, Size,
    Window, div, point, prelude::*, px,
};
use std::cmp::Reverse;

/// How many rows are measured to find the width of a list.
const MEASURED: usize = 32;

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sizes = self.sizes();
        let room = self.room.unwrap_or_else(|| window.viewport_size());
        let footer = self.footer(cx);
        let footer_height = footer.as_ref().map_or(px(0.), |_| sizes.footer);
        let viewport = self.place_list(room, footer_height);
        let list = self.list(viewport, window, cx);
        let field = self.field(window, cx);

        let (least, most) = sizes.width;
        let widest = most.min(room.width - SIDE_MARGIN * 2.);
        let width = match least == most {
            true => widest,
            false => self.natural_width(window).max(least).min(widest),
        };
        let card = popup(self.elevation(), window, cx)
            .id("picker")
            .occlude()
            .flex()
            .flex_col()
            .w(width)
            .rounded(sizes.radius)
            .child(field)
            .children(self.scopes(cx))
            .children(self.about(cx))
            .child(div().flex_none().h(sizes.list_gap))
            .child(list)
            .children(footer)
            // The field keeps the focus.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, _| {
                this.pointer_moved(event.position);
            }))
            // The click goes on to what is under the pointer.
            .on_mouse_down_out(cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                let opener = this.opener.as_ref().and_then(|opener| opener.bounds());
                if !opener.is_some_and(|button| button.contains(&event.position)) {
                    this.dismiss(true, cx);
                }
            }));
        match sizes.top {
            None => card,
            Some(top) => card.absolute().top(top).left((room.width - width) / 2.),
        }
    }
}

impl Picker {
    fn elevation(&self) -> Elevation {
        match self.kind {
            Kind::Palette | Kind::Switcher => Elevation::Palette,
            Kind::Popup => Elevation::Popup,
        }
    }

    /// Finds the height of the list and brings the selected row into view.
    fn place_list(&mut self, room: Size<Pixels>, footer: Pixels) -> Pixels {
        let sizes = self.sizes();
        let above = sizes.top.unwrap_or_default() + sizes.inset + sizes.field + sizes.list_gap;
        let above = match self.page().scopes.is_empty() {
            true => above,
            false => above + sizes.scopes,
        };
        let most = sizes.list_height.min(room.height - above - BOTTOM_MARGIN) - footer;
        let most = most.max(sizes.row * 3.);

        let state = self.current_mut();
        let viewport = state.list.height().min(most);
        let scroll = -state.scroll.offset().y;
        let scroll = match (state.reveal.take(), state.selected) {
            (Some(Reveal::Nearest), Some(row)) => state.list.reveal(row, scroll, viewport),
            (Some(Reveal::Center), Some(row)) => state.list.center(row, viewport),
            _ => state.list.limit(scroll, viewport),
        };
        state.scroll.set_offset(point(px(0.), -scroll));
        self.viewport = viewport;
        viewport
    }

    /// As wide as the widest row. Measuring thousands of names would take longer than a frame: the
    /// widest one is among the longest ones.
    fn natural_width(&self, window: &Window) -> Pixels {
        let sections = &self.current().page.sections;
        let mut items: Vec<_> = sections.iter().flat_map(|section| &section.items).collect();
        if items.len() > MEASURED {
            items.select_nth_unstable_by_key(MEASURED, |item| Reverse(item.length()));
            items.truncate(MEASURED);
        }
        let widths = items.iter().map(|item| self.row_width(item, window));
        widths.fold(px(0.), Pixels::max) + self.sizes().inset * 2.
    }

    /// The end of the best answer, after the typed text while there is room.
    fn rest(&self, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let rest = self.completed_by()?;
        let typed = text_width(&self.current().typed, TextRole::Row, window);
        let rest = div()
            .absolute()
            .top_0()
            .left(typed)
            .right_0()
            .overflow_hidden()
            .text_color(Theme::get(cx).surfaces.placeholder)
            .child(fading_text(rest));
        Some(rest)
    }

    fn field(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let sizes = self.sizes();
        let state = self.current();
        let input = text_field(&self.field, cx);
        let surfaces = &Theme::get(cx).surfaces;
        let start = match &state.page.title {
            Some(title) => chip(title, cx),
            None => div()
                .flex_none()
                .pl(sizes.field_icon_x)
                .pr(sizes.field_gap)
                .child(
                    Icon::Search
                        .view(sizes.field_icon)
                        .text_color(surfaces.text_secondary),
                ),
        };
        let clears = self.kind == Kind::Switcher && !state.typed.is_empty();
        let clear = clears.then(|| {
            Icon::ClearText
                .view(px(14.))
                .id("clear")
                .text_color(surfaces.text_secondary)
                .hover(|icon| icon.text_color(surfaces.text))
                .on_click(cx.listener(|this, _, window, cx| this.set_text("", window, cx)))
        });
        let waits = state.page.loading && !state.is_empty();
        let waits = waits.then(|| working("loading", None, surfaces.text_secondary));
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(sizes.field)
            .mt(sizes.inset)
            .mx(sizes.inset)
            .pr(sizes.row_padding)
            .rounded(sizes.field_radius)
            .bg(surfaces.popup_field)
            .text_role(TextRole::Row)
            .child(start)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .child(input)
                    .children(self.rest(window, cx)),
            )
            .children(waits)
            .children(clear)
    }

    /// The pills under the field.
    fn scopes(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (sizes, page) = (self.sizes(), self.page());
        if page.scopes.is_empty() {
            return None;
        }
        let surfaces = &Theme::get(cx).surfaces;
        let pills = page.scopes.iter().enumerate().map(|(index, name)| {
            let is_shown = index == page.scope;
            div()
                .id(("scope", index))
                .flex()
                .items_center()
                .h(px(22.))
                .px(px(10.))
                .rounded_full()
                .text_color(surfaces.text_secondary)
                .when(is_shown, |pill| {
                    pill.bg(surfaces.button_active).text_color(surfaces.text)
                })
                .child(name.clone())
                .on_click(cx.listener(move |this, _, _, cx| this.show_scope(index, cx)))
        });
        let pills = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .h(sizes.scopes)
            .px(sizes.inset)
            .text_role(TextRole::Heading)
            .children(pills);
        Some(pills)
    }

    /// The message of the page. It can be long, such as what `ssh` printed.
    fn about(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        const TALLEST: Pixels = px(180.);
        let sizes = self.sizes();
        let message = self.page().message.clone()?;
        let message = div()
            .id(("message", self.depth()))
            .flex_none()
            .max_h(TALLEST)
            .overflow_y_scroll()
            .mt(sizes.list_gap + sizes.inset)
            .px(sizes.inset + sizes.row_padding)
            .text_role(TextRole::CardText)
            .text_color(Theme::get(cx).surfaces.text_secondary)
            .child(message);
        Some(message)
    }

    fn list(
        &mut self,
        viewport: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let sizes = self.sizes();
        let state = self.current();
        if state.is_empty() {
            return self.message(cx).into_any_element();
        }
        let scroll = state.scroll.clone();
        let height = state.list.height();
        let visible = state.list.visible(-scroll.offset().y, viewport);
        let rows: Vec<_> = visible
            .map(|index| {
                let row = self.current().list.rows[index].clone();
                let view = match &row.content {
                    Content::Heading(title) => self.heading(title, cx).into_any_element(),
                    Content::Line => line(sizes, cx).into_any_element(),
                    Content::Item(place) => self.item_row(index, *place, window, cx),
                    Content::Typed => self.typed_row(index, window, cx),
                };
                div()
                    .absolute()
                    .top(row.top)
                    .left(sizes.inset)
                    .right(sizes.inset)
                    .h(row.height)
                    .child(view)
            })
            .collect();
        let list = div()
            .id(("rows", self.depth()))
            .h(viewport)
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .child(div().relative().w_full().h(height).children(rows));
        scroll_bar(
            ("bar", self.depth()),
            list,
            &scroll,
            ShowBar::WhenMoving,
            cx,
        )
        .flex_none()
        .into_any_element()
    }

    fn heading(&self, title: &SharedString, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .size_full()
            .items_center()
            .px(self.sizes().row_padding)
            .text_role(TextRole::Heading)
            .text_color(Theme::get(cx).surfaces.text_secondary)
            .child(fading_text(title.clone()))
    }

    /// What the list says when it has no row.
    fn message(&self, cx: &Context<Self>) -> Div {
        let page = self.page();
        let color = Theme::get(cx).surfaces.text_secondary;
        let text = page.empty.clone().unwrap_or_else(|| "No Results".into());
        let message = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(self.sizes().message)
            .px(self.sizes().row_padding)
            .text_role(TextRole::Row)
            .text_color(color);
        match page.loading {
            true => message.child(working("loading", None, color)),
            false => message.child(fading_text(text)),
        }
    }

    /// The keys of the page, or why the chosen row cannot be. A small list has no room for keys.
    fn footer(&self, cx: &Context<Self>) -> Option<Div> {
        let sizes = self.sizes();
        let theme = Theme::get(cx);
        let footer = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_end()
            .gap(px(14.))
            .h(sizes.footer)
            .px(sizes.inset + sizes.row_padding)
            .border_t_1()
            .border_color(theme.surfaces.popup_divider)
            .text_role(TextRole::Caption)
            .text_color(theme.surfaces.text_secondary);
        if let Some(reason) = &self.refusal {
            let icon = Icon::Info
                .view(px(12.))
                .text_color(theme.surfaces.text_secondary);
            let reason = div().flex_1().min_w_0().child(fading_text(reason.clone()));
            return Some(footer.gap(px(6.)).child(icon).child(reason));
        }
        let note = self.page().note.clone();
        let mut hints = hints(self.current());
        if self.kind == Kind::Popup {
            hints.clear();
        }
        (note.is_some() || !hints.is_empty()).then(|| {
            let note = note.map(|note| div().flex_1().min_w_0().child(fading_text(note)));
            footer
                .children(note)
                .children(hints.into_iter().map(|(label, keys)| {
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(6.))
                        .child(label)
                        .child(keycap(keys, cx))
                }))
        })
    }
}

/// What the keys do, the main one last.
fn hints(state: &PageState) -> Vec<(SharedString, SharedString)> {
    let page = &state.page;
    let mut hints: Vec<_> = page
        .actions
        .iter()
        .map(|action| (action.label.clone(), keys::readable(action.keys)))
        .collect();
    let enter = keys::readable("enter");
    if let Mode::Several { confirm } = &page.mode {
        let label = page.enter.clone().unwrap_or_else(|| "Select".into());
        hints.push((label, enter));
        let confirm = match state.ticked().len() {
            0 => confirm.clone(),
            count => format!("{confirm} {count}").into(),
        };
        hints.push((confirm, keys::readable(CONFIRM_KEYS)));
    } else if let Some(label) = &page.enter {
        hints.push((label.clone(), enter));
    }
    hints
}

/// The name of the page, in the field.
fn chip(title: &SharedString, cx: &Context<Picker>) -> Div {
    let surfaces = &Theme::get(cx).surfaces;
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(20.))
        .max_w(px(160.))
        .ml(px(5.))
        .mr(px(6.))
        .px(px(7.))
        .rounded(px(6.))
        .bg(surfaces.popup_chip)
        .text_role(TextRole::Chip)
        .child(fading_text(title.clone()))
}

fn line(sizes: Sizes, cx: &Context<Picker>) -> Div {
    div()
        .flex()
        .size_full()
        .items_center()
        .px(sizes.row_padding)
        .child(
            div()
                .w_full()
                .h(px(1.))
                .bg(Theme::get(cx).surfaces.popup_divider),
        )
}
