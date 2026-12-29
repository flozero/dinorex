//! The small picture of what is carried.

use super::Chip;
use dinorex_ui::{
    Elevation, Metrics, TextRole, Theme, Typography, deck_width, fading_text, popup, text_width,
    tile_deck,
};
use gpui::{Bounds, IntoElement, Pixels, Point, Size, Window, point, prelude::*, px, size};

const PADDING: Pixels = px(10.);
const GAP: Pixels = px(8.);
const WIDEST: Pixels = px(220.);
/// A tab can have more panes than there is room for their icons.
const MOST_TILES: usize = 5;
/// From the pointer to the corner of the chip, so that it does not hide the target.
pub const FROM_POINTER: Point<Pixels> = point(px(10.), px(12.));

pub fn size_of(chip: &Chip, window: &Window, cx: &gpui::App) -> Size<Pixels> {
    let metrics = Metrics::get(cx);
    let tiles = deck_width(chip.tiles.len().min(MOST_TILES), metrics.tab_icon);
    let text = text_width(&chip.title, TextRole::Row, window).ceil();
    let width = PADDING * 2. + tiles + GAP + text + px(2.);
    size(width.min(WIDEST), metrics.tab_height)
}

/// Its place at the pointer, whole in the window.
pub fn place(size: Size<Pixels>, pointer: Point<Pixels>, room: Bounds<Pixels>) -> Bounds<Pixels> {
    let last = room.bottom_right() - point(size.width, size.height);
    let origin = pointer + FROM_POINTER;
    let origin = point(
        origin.x.min(last.x).max(room.left()),
        origin.y.min(last.y).max(room.top()),
    );
    Bounds::new(origin, size)
}

pub fn view(chip: &Chip, window: &Window, cx: &gpui::App) -> impl IntoElement + use<> {
    let metrics = Metrics::get(cx);
    let tiles = &chip.tiles[..chip.tiles.len().min(MOST_TILES)];
    popup(Elevation::Popup, window, cx)
        .size_full()
        .rounded(metrics.tab_height / 2.)
        .flex()
        .items_center()
        .gap(GAP)
        .px(PADDING)
        .text_role(TextRole::Row)
        .text_color(Theme::get(cx).surfaces.text)
        .child(tile_deck(tiles, metrics.tab_icon, None, cx).flex_none())
        .child(
            gpui::div()
                .flex_1()
                .min_w_0()
                .child(fading_text(chip.title.clone())),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chip_stays_whole_in_the_window() {
        let room = Bounds::new(point(px(24.), px(24.)), size(px(400.), px(300.)));
        let chip = size(px(100.), px(30.));
        let origin = |x: f32, y: f32| place(chip, point(px(x), px(y)), room).origin;
        assert_eq!(origin(200., 100.), point(px(210.), px(112.)));
        assert_eq!(origin(900., -50.), point(px(324.), px(24.)));
        assert_eq!(origin(-90., 900.), point(px(24.), px(294.)));
    }
}
