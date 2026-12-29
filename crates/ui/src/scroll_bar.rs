//! The bar on the right of what scrolls. It takes no room: it is over the content.

use crate::{Motion, Theme};
use gpui::{App, Div, ElementId, IntoElement, ParentElement, Pixels, Styled, div, px};
use gpui_base::{Scrollbar, ScrollbarHandle, ScrollbarMode, ScrollbarMotion, ScrollbarStyles};
use std::time::Duration;

const WIDTH: Pixels = px(6.);
const HELD_WIDTH: Pixels = px(8.);
const INSET: Pixels = px(3.);
const SHORTEST: Pixels = px(28.);
/// How long it stays after the last move.
const SHOWN: Duration = Duration::from_millis(800);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShowBar {
    /// While there is something to scroll. For pages, so that one sees that there is more.
    Always,
    /// While the user scrolls. For lists.
    WhenMoving,
}

/// Puts the bar over `content`, that has this handle. The parent gives the size.
pub fn scroll_bar(
    id: impl Into<ElementId>,
    content: impl IntoElement,
    handle: &(impl ScrollbarHandle + Clone),
    show: ShowBar,
    cx: &App,
) -> Div {
    let color = Theme::get(cx).surfaces.text;
    let mode = match show {
        ShowBar::Always => ScrollbarMode::Always,
        ShowBar::WhenMoving => ScrollbarMode::Scrolling,
    };
    let thumb = |opacity: f32, width: Pixels| {
        move |thumb: gpui_base::ScrollbarThumbStyle| {
            thumb
                .bg(color.opacity(opacity))
                .width(width)
                .inset(INSET)
                .radius(width / 2.)
                .min_length(SHORTEST)
        }
    };
    let clear = |track: gpui_base::ScrollbarTrackStyle| track.bg(gpui::transparent_black());
    let bar = Scrollbar::vertical(handle)
        .id(id)
        .mode(mode)
        .styles(|styles: ScrollbarStyles| {
            styles
                .track(clear)
                .track_hover(clear)
                .track_active(clear)
                .thumb(thumb(0.25, WIDTH))
                .thumb_hover(thumb(0.4, HELD_WIDTH))
                .thumb_active(thumb(0.5, HELD_WIDTH))
        });
    div().relative().child(content).child(bar)
}

/// The motion is the same for every bar.
pub(crate) fn init(cx: &mut App) {
    let motion = ScrollbarMotion::default()
        .with_idle(SHOWN)
        .with_enter(Motion::PopupIn.duration())
        .with_exit(Motion::PopupOut.duration())
        .with_expand(Motion::Hover.duration());
    let theme = gpui_base::Theme::global_mut(cx);
    theme.scrollbar = theme.scrollbar.clone().with_motion(motion);
}
