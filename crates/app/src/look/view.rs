//! How Quick Look is drawn.

use super::read::{Contents, Entry, Holds};
use super::{QuickLook, Shown};
use dinorex_term_view::Target;
use dinorex_ui::{
    Elevation, Icon, PillKind, Settings, ShowBar, TextRole, Theme, Tooltip, Typography,
    fading_text, icon_button, pill_button, popup, scroll_bar, working,
};
use gpui::{
    AnyElement, App, Context, Div, ObjectFit, Pixels, SharedString, Size, Window, div, img, point,
    prelude::*, px, size, uniform_list,
};
use std::sync::Arc;

/// Lines for one press of Page Down.
pub const PAGE: f32 = 20.;
const HEADER: Pixels = px(44.);
const LINE_HEIGHT: Pixels = px(18.);
/// The room around the card.
const AROUND: Pixels = px(48.);
const LARGEST: Size<Pixels> = size(px(960.), px(720.));
/// For what has nothing more than a name.
const SMALL: Size<Pixels> = size(px(420.), px(220.));

impl QuickLook {
    pub(super) fn scroll_by(&mut self, lines: f32, cx: &mut Context<Self>) {
        let list = self.scroll.0.borrow().base_handle.clone();
        let offset = list.offset();
        let y = offset.y - LINE_HEIGHT * lines;
        let y = y.max(-list.max_offset().y).min(px(0.));
        list.set_offset(point(offset.x, y));
        cx.notify();
    }

    /// The size of the card: a picture gives its own shape.
    fn size(&self, window: &Window) -> Size<Pixels> {
        let room = window.viewport_size();
        let most = size(
            LARGEST.width.min(room.width - AROUND * 2.),
            LARGEST.height.min(room.height - AROUND * 2.),
        );
        let wanted = match &self.shown {
            Shown::Ready(Contents { holds, .. }) => match holds {
                Holds::Picture { width, height, .. } => {
                    fit(size(*width, *height), most, window.scale_factor())
                }
                Holds::Text(_) | Holds::Folder(_) => most,
                Holds::Other => SMALL,
            },
            Shown::Reading(_) | Shown::Failed(_) => SMALL,
        };
        size(wanted.width.min(most.width), wanted.height.min(most.height))
    }

    fn header(&self, cx: &mut Context<Self>) -> Div {
        let surfaces = &Theme::get(cx).surfaces;
        let about = match &self.shown {
            Shown::Ready(contents) => Some(contents.about.clone()),
            _ => None,
        };
        let count = self.items.len();
        let step = |id, icon, label, forward| {
            icon_button(id, icon)
                .pane_header()
                .tooltip(Tooltip::new(label))
                .on_click(cx.listener(move |this, _, window, cx| this.step(forward, window, cx)))
        };
        let steps = (count > 1).then(|| {
            let place = format!("{} of {count}", self.at + 1);
            div()
                .flex()
                .items_center()
                .gap(px(2.))
                .text_role(TextRole::Caption)
                .text_color(surfaces.text_secondary)
                .child(place)
                .child(step("previous", Icon::ChevronUp, "Previous", false))
                .child(step("next", Icon::ChevronDown, "Next", true))
        });
        let open = pill_button("open", "Open", PillKind::Quiet, cx).on_click(cx.listener(
            |this, _, window, cx| {
                // A click meant for what was there before.
                if this.calm.is_calm() {
                    this.open(window, cx);
                }
            },
        ));
        let close = icon_button("close", Icon::Close)
            .pane_header()
            .tooltip(Tooltip::new("Close"))
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(HEADER)
            .px(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_role(TextRole::SessionName)
                            .child(fading_text(self.title())),
                    )
                    .children(about.map(|about| {
                        div()
                            .text_role(TextRole::Caption)
                            .text_color(surfaces.text_secondary)
                            .truncate()
                            .child(about)
                    })),
            )
            .children(steps)
            .child(open)
            .child(close)
    }

    fn body(&self, cx: &App) -> AnyElement {
        let theme = Theme::get(cx);
        let place = div().relative().flex_1().min_h_0().w_full();
        if let Target::Address(address) = self.item() {
            let text = "This is a web page. It opens in your browser.";
            return place
                .child(only_words(address.clone().into(), text, cx))
                .into_any_element();
        }
        match &self.shown {
            Shown::Reading(percent) => {
                let color = theme.surfaces.text_secondary;
                let working = working("quick-look-progress", *percent, color);
                place
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(working)
                    .into_any_element()
            }
            Shown::Failed(why) => place
                .child(only_words("Nothing to Show".into(), why, cx))
                .into_any_element(),
            Shown::Ready(contents) => match &contents.holds {
                Holds::Picture { data, .. } => place
                    .bg(theme.surfaces.popup_field)
                    .child(
                        img(data.clone())
                            .absolute()
                            .inset_0()
                            .size_full()
                            .object_fit(ObjectFit::Contain),
                    )
                    .into_any_element(),
                Holds::Text(lines) => place.child(self.text(lines.clone(), cx)).into_any_element(),
                Holds::Folder(names) => place
                    .child(self.names(names.clone(), cx))
                    .into_any_element(),
                Holds::Other => {
                    let text = "It can only be seen in the app that opens it.";
                    place
                        .child(only_words(contents.about.clone(), text, cx))
                        .into_any_element()
                }
            },
        }
    }

    fn text(&self, lines: Arc<[SharedString]>, cx: &App) -> AnyElement {
        let count = lines.len();
        let settings = Settings::get(cx);
        let list = uniform_list("text", count, move |range, _, _| {
            let shown = range.map(|index| {
                div()
                    .h(LINE_HEIGHT)
                    .line_height(LINE_HEIGHT)
                    .whitespace_nowrap()
                    .child(lines[index].clone())
            });
            shown.collect::<Vec<_>>()
        })
        .track_scroll(&self.scroll)
        .size_full()
        .px(px(14.))
        .py(px(8.))
        .bg(Theme::get(cx).surfaces.popup_field)
        .font_family(settings.terminal_font.clone())
        .text_size(px(12.));
        self.with_bar(list, cx)
    }

    fn names(&self, names: Arc<[Entry]>, cx: &App) -> AnyElement {
        let color = Theme::get(cx).surfaces.text_secondary;
        let list = uniform_list("names", names.len(), move |range, _, _| {
            let shown = range.map(|index| {
                let entry = &names[index];
                let icon = match entry.is_folder {
                    true => Icon::Folder,
                    false => Icon::Document,
                };
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(24.))
                    .text_role(TextRole::Row)
                    .child(icon.view(px(14.)).text_color(color))
                    .child(entry.name.clone())
            });
            shown.collect::<Vec<_>>()
        })
        .track_scroll(&self.scroll)
        .size_full()
        .px(px(14.))
        .py(px(8.))
        .bg(Theme::get(cx).surfaces.popup_field);
        self.with_bar(list, cx)
    }

    fn with_bar(&self, list: impl IntoElement, cx: &App) -> AnyElement {
        scroll_bar("bar", list, &self.scroll, ShowBar::Always, cx)
            .size_full()
            .into_any_element()
    }
}

/// The largest size with this shape that has room, and never larger than the picture.
fn fit(picture: Size<f32>, most: Size<Pixels>, scale: f32) -> Size<Pixels> {
    let own = size(px(picture.width / scale), px(picture.height / scale));
    let room = size(most.width, most.height - HEADER);
    let share = (room.width / own.width)
        .min(room.height / own.height)
        .min(1.);
    size(
        (own.width * share).max(SMALL.width),
        (own.height * share).max(SMALL.height - HEADER) + HEADER,
    )
}

fn only_words(title: SharedString, text: &str, cx: &App) -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .px(px(24.))
        .text_center()
        .child(
            div()
                .max_w_full()
                .text_role(TextRole::PaneTitle)
                .child(title),
        )
        .child(
            div()
                .text_role(TextRole::Caption)
                .text_color(Theme::get(cx).surfaces.text_secondary)
                .child(text.to_owned()),
        )
}

impl Render for QuickLook {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.visible >= 1. && !self.calm.has_begun() {
            cx.defer_in(window, Self::take_keyboard);
        }
        let size = self.size(window);
        let card = popup(Elevation::Palette, window, cx)
            .id("quick-look")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .occlude()
            .w(size.width)
            .h(size.height)
            .flex()
            .flex_col()
            .child(self.header(cx))
            .child(self.body(cx));
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(card)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_keeps_its_shape() {
        let most = size(px(960.), px(720.));
        let wide = fit(size(4000., 1000.), most, 1.);
        assert_eq!(wide, size(px(960.), px(240.) + HEADER));
        let small = fit(size(16., 16.), most, 1.);
        assert_eq!(small, SMALL);
        // Each pixel of the picture is one of the screen.
        assert_eq!(fit(size(1600., 1200.), most, 2.).width, px(800.));
    }
}
