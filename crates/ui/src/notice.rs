//! A short message in a corner of the window, and how one looks.

use crate::{
    Icon, PillKind, TextRole, Theme, Tooltip, Typography, pill_button, text_width, working,
};
use gpui::{
    AnyElement, App, Div, Hsla, Pixels, SharedString, Size, Window, div, prelude::*, px, size,
};
use std::rc::Rc;

const ICON: Pixels = px(17.);
const BUTTON_PADDING: Pixels = px(10.);
const CLOSE: Pixels = px(24.);
/// Between the text and the buttons, then between the buttons.
const TEXT_GAP: Pixels = px(12.);
const BUTTON_GAP: Pixels = px(6.);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    Info,
    Done,
    Warning,
    Error,
    /// Something is going on, 0 to 100 % done when that is known. It stays until it is closed.
    Busy(Option<u8>),
}

pub(crate) type OnClick = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone)]
pub struct Notice {
    pub kind: NoticeKind,
    pub title: SharedString,
    pub detail: Option<SharedString>,
    pub(crate) button: Option<(SharedString, OnClick)>,
    pub topic: Option<SharedString>,
}

impl Notice {
    pub fn new(kind: NoticeKind, title: impl Into<SharedString>) -> Self {
        Self {
            kind,
            title: title.into(),
            detail: None,
            button: None,
            topic: None,
        }
    }

    /// Up to two lines under the title. Each one ends in "…" when it is too long.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// A click on the button also closes the notice.
    pub fn button(
        mut self,
        label: impl Into<SharedString>,
        run: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.button = Some((label.into(), Rc::new(run)));
        self
    }

    /// A notice takes the place of the last one about the same topic.
    pub fn about(mut self, topic: impl Into<SharedString>) -> Self {
        self.topic = Some(topic.into());
        self
    }

    /// Does what a click on the button does.
    pub fn press(&self, window: &mut Window, cx: &mut App) {
        if let Some((_, run)) = &self.button {
            run(window, cx);
        }
    }

    fn lines(&self) -> Vec<SharedString> {
        let detail = self.detail.as_deref().unwrap_or_default();
        let lines = detail.lines().filter(|line| !line.trim().is_empty());
        lines.take(2).map(SharedString::new).collect()
    }

    fn height(&self) -> Pixels {
        match self.lines().len() {
            0 => px(40.),
            count => px(40. + 16. * count as f32),
        }
    }

    /// From the left edge to the icon.
    fn icon_x(&self) -> Pixels {
        match self.detail {
            Some(_) => px(17.),
            None => px(14.),
        }
    }

    fn text_x(&self) -> Pixels {
        self.icon_x() + ICON + px(11.)
    }

    /// The space after the round button is the same as above and below it.
    fn end(&self) -> Pixels {
        (self.height() - CLOSE) / 2.
    }

    /// As wide as the text, up to `widest`.
    pub(crate) fn size(&self, widest: Pixels, window: &Window) -> Size<Pixels> {
        let title = text_width(&self.title, TextRole::NoticeTitle, window);
        let lines = self.lines().into_iter();
        let detail = lines.map(|line| text_width(&line, TextRole::Caption, window));
        let detail = detail.fold(px(0.), Pixels::max);
        let button = self.button.as_ref().map_or(px(0.), |(label, _)| {
            text_width(label, TextRole::CardButton, window) + BUTTON_PADDING * 2. + BUTTON_GAP
        });
        // One more point, so that rounding never cuts the last letter.
        let text = title.max(detail) + px(1.);
        let width = self.text_x() + text + TEXT_GAP + button + CLOSE + self.end();
        size(width.min(widest), self.height())
    }

    /// What is on the pill. `close` closes the notice.
    pub(crate) fn content(
        &self,
        size: Size<Pixels>,
        close: OnClick,
        shortcut: Option<SharedString>,
        cx: &App,
    ) -> Div {
        let theme = Theme::get(cx);
        let surfaces = &theme.surfaces;
        let color = match self.kind {
            NoticeKind::Error => theme.palette.danger,
            NoticeKind::Warning => theme.palette.warning,
            NoticeKind::Info | NoticeKind::Done | NoticeKind::Busy(_) => surfaces.text,
        };
        let text = div()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .text_role(TextRole::NoticeTitle)
                    .text_color(color)
                    .truncate()
                    .child(self.title.clone()),
            )
            .children(self.lines().into_iter().map(|line| {
                div()
                    .mt(px(1.))
                    .text_role(TextRole::Caption)
                    .text_color(surfaces.text_secondary)
                    .truncate()
                    .child(line)
            }));
        let button = self.button.clone().map(|(label, run)| {
            let close = close.clone();
            pill_button("notice-button", label, PillKind::Quiet, cx).on_click(
                move |_, window, cx| {
                    close(window, cx);
                    run(window, cx);
                },
            )
        });
        let tooltip = Tooltip::new("Dismiss Notice").shortcut(shortcut);
        let close = pill_button("notice-close", "", PillKind::Quiet, cx)
            .size(CLOSE)
            .px(px(0.))
            .child(Icon::Close.view(px(13.)).text_color(surfaces.text))
            .tooltip(tooltip.build())
            .on_click(move |_, window, cx| close(window, cx));
        div()
            .flex()
            .flex_none()
            .items_center()
            .w(size.width)
            .h(size.height)
            .pl(self.icon_x())
            .pr(self.end())
            .child(self.icon(color))
            .child(text.ml(self.text_x() - self.icon_x() - ICON))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(BUTTON_GAP)
                    .ml(TEXT_GAP)
                    .children(button)
                    .child(close),
            )
    }

    fn icon(&self, color: Hsla) -> AnyElement {
        let icon = match self.kind {
            NoticeKind::Info => Icon::InfoFilled,
            NoticeKind::Done => Icon::DoneFilled,
            NoticeKind::Warning | NoticeKind::Error => Icon::WarningFilled,
            NoticeKind::Busy(progress) => {
                let working = working("notice-progress", progress, color);
                let place = div().flex_none().w(ICON).flex().justify_center();
                return place.child(working).into_any_element();
            }
        };
        icon.view(ICON).text_color(color).into_any_element()
    }
}
