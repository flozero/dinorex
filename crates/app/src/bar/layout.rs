//! Where the parts of the bar go. Only numbers here.

use dinorex_ui::Metrics;
use gpui::{Pixels, px};

/// Between two tabs, where the divider is.
pub const GAP: Pixels = px(1.);
/// Around the tabs, inside their track.
pub const INSET: Pixels = px(2.);
/// Between the session button, the tabs and the buttons.
pub const SPACE: Pixels = px(8.);
const NARROWEST: Pixels = px(64.);
const WIDEST: Pixels = px(240.);
/// Under this width a tab has no icon, and under the next one no working dots.
const ICON_FROM: Pixels = px(52.);
const DOTS_FROM: Pixels = px(96.);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabsLayout {
    /// The space the tabs and their track can take.
    pub available: Pixels,
    pub track: Pixels,
    pub tab: Pixels,
    pub count: usize,
}

impl TabsLayout {
    /// `frozen` keeps the width the tabs had, while the pointer closes them one by one.
    pub fn new(available: Pixels, count: usize, fill: bool, frozen: Option<Pixels>) -> Self {
        let gaps = GAP * count.saturating_sub(1) as f32;
        let room = available - INSET * 2. - gaps;
        let widest = if fill { Pixels::MAX } else { WIDEST };
        let shared = (room / count.max(1) as f32).floor().min(widest);
        let tab = frozen.unwrap_or(shared).max(NARROWEST);
        let wanted = tab * count as f32 + gaps + INSET * 2.;
        Self {
            available,
            track: wanted.min(available),
            tab,
            count,
        }
    }

    /// From the start of the first tab to the start of this one.
    pub fn start(&self, index: usize) -> Pixels {
        (self.tab + GAP) * index as f32
    }

    fn hidden(&self) -> Pixels {
        let content = self.start(self.count) - GAP;
        (content - (self.track - INSET * 2.)).max(px(0.))
    }

    /// How far the tabs can be scrolled, starting from `scroll`.
    pub fn clamp_scroll(&self, scroll: Pixels) -> Pixels {
        scroll.min(self.hidden()).max(px(0.))
    }

    /// The scroll that shows this tab whole, as close as possible to `scroll`.
    pub fn reveal(&self, index: usize, scroll: Pixels) -> Pixels {
        /// A part of the next tab, to see that there is one.
        const PEEK: Pixels = px(24.);
        let start = self.start(index);
        let end = start + self.tab;
        let view = self.track - INSET * 2.;
        self.clamp_scroll(scroll.max(end + PEEK - view).min(start - PEEK))
    }

    /// The fades at the start and the end of the track.
    pub fn fades(&self, scroll: Pixels) -> (Pixels, Pixels) {
        const FADE: Pixels = px(18.);
        (
            FADE.min(scroll),
            FADE.min(self.hidden() - scroll).max(px(0.)),
        )
    }
}

/// What fits in a tab of this width.
pub fn shows_icon(width: Pixels) -> bool {
    width >= ICON_FROM
}

pub fn shows_dots(width: Pixels) -> bool {
    width >= DOTS_FROM
}

/// The room for the tabs in a bar of this width, next to its buttons.
pub fn room_for_tabs(
    bar: Pixels,
    session_button: Pixels,
    buttons: f32,
    metrics: &Metrics,
) -> Pixels {
    bar - metrics.bar_inset * 2. - session_button - SPACE * 2. - metrics.bar_button * buttons
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(available: f32, count: usize) -> TabsLayout {
        TabsLayout::new(px(available), count, false, None)
    }

    #[test]
    fn tabs_share_the_room_up_to_their_largest_width() {
        assert_eq!(layout(900., 2).tab, px(240.));
        assert_eq!(layout(900., 2).track, px(485.));
        assert_eq!(layout(610., 6).tab, px(100.));
        assert_eq!(TabsLayout::new(px(900.), 2, true, None).tab, px(447.));
    }

    #[test]
    fn many_tabs_scroll() {
        let many = layout(400., 10);
        assert_eq!((many.tab, many.track), (px(64.), px(400.)));
        assert_eq!(many.clamp_scroll(px(1000.)), px(253.));
        assert_eq!(many.reveal(9, px(0.)), px(253.));
        assert_eq!(many.reveal(0, px(253.)), px(0.));
        assert_eq!(many.reveal(2, px(20.)), px(20.), "already whole");
        assert_eq!(many.fades(px(0.)), (px(0.), px(18.)));
        assert_eq!(layout(900., 2).fades(px(0.)), (px(0.), px(0.)));
    }

    #[test]
    fn the_width_stays_while_the_mouse_closes_tabs() {
        let before = layout(610., 6).tab;
        let after = TabsLayout::new(px(610.), 5, false, Some(before));
        assert_eq!(after.tab, before);
        assert!(after.track < px(610.));
    }

    #[test]
    fn small_tabs_show_less() {
        assert!(shows_icon(px(64.)) && !shows_dots(px(64.)));
        assert!(!shows_icon(px(51.)));
        assert!(shows_dots(px(96.)));
    }
}
