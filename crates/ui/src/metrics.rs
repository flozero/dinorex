//! Sizes that change between Comfortable and Compact.

use crate::{Density, Settings};
use gpui::{App, Pixels, px};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub bar_height: Pixels,
    /// Space around the panes on the left, right and bottom. None under the bar.
    pub pane_margin: Pixels,
    pub pane_gap: Pixels,
    pub pane_radius: Pixels,
    pub tab_track_height: Pixels,
    pub tab_height: Pixels,
    pub tab_icon: Pixels,
    pub bar_button: Pixels,
    /// From the bar's buttons and tabs to the window's edge.
    pub bar_inset: Pixels,
}

impl Metrics {
    pub fn get(cx: &App) -> Self {
        Self::new(Settings::get(cx).density)
    }

    pub fn new(density: Density) -> Self {
        let comfortable = Self {
            bar_height: px(46.),
            pane_margin: px(8.),
            pane_gap: px(8.),
            pane_radius: px(10.),
            tab_track_height: px(34.),
            tab_height: px(30.),
            tab_icon: px(16.),
            bar_button: px(34.),
            bar_inset: px(6.),
        };
        match density {
            Density::Comfortable => comfortable,
            Density::Compact => Self {
                bar_height: px(40.),
                pane_margin: px(0.),
                pane_gap: px(0.),
                pane_radius: px(0.),
                tab_track_height: px(32.),
                tab_height: px(28.),
                tab_icon: px(14.),
                bar_inset: px(4.),
                ..comfortable
            },
        }
    }
}
