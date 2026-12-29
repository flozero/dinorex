//! Sizes that change between Comfortable and Compact.

use crate::{Density, Settings};
use gpui::{App, Pixels, Size, px, size};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub bar_height: Pixels,
    /// Space around the panes on the left, right and bottom. None under the bar.
    pub pane_margin: Pixels,
    pub pane_gap: Pixels,
    pub pane_radius: Pixels,
    pub pane_header: Pixels,
    /// From the edge of the pane to the title.
    pub pane_header_inset: Pixels,
    /// Floating panes keep round corners when the others touch.
    pub floating_radius: Pixels,
    /// How far the handle on the edge of a floating pane reaches, inside and outside.
    pub floating_handle: Pixels,
    /// A minimized floating pane.
    pub capsule: Size<Pixels>,
    pub capsule_gap: Pixels,
    /// From the capsules to the edges of the panes.
    pub capsule_margin: Pixels,
    /// A divider stops there. Smaller panes exist only when the window is too small.
    pub pane_min: Size<Pixels>,
    /// The width of the invisible handle over a divider.
    pub divider_handle: Pixels,
    pub tab_track_height: Pixels,
    pub tab_height: Pixels,
    pub tab_icon: Pixels,
    pub bar_button: Pixels,
    /// From the bar's buttons and tabs to the window's edge.
    pub bar_inset: Pixels,
    pub sidebar_header: Pixels,
    pub sidebar_button: Pixels,
    /// From the top of the window to the first heading of the sidebar.
    pub sidebar_list_top: Pixels,
    pub sidebar_row_height: Pixels,
    pub sidebar_row_gap: Pixels,
    pub sidebar_inset: Pixels,
    pub sidebar_heading_height: Pixels,
    pub sidebar_session_gap: Pixels,
    /// Between the last row of a host and the heading of the next one.
    pub sidebar_host_gap: Pixels,
    pub sidebar_icon: Pixels,
    /// From the edge of a row to its title.
    pub sidebar_title_x: Pixels,
    pub sidebar_footer: Pixels,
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
            pane_header: px(36.),
            pane_header_inset: px(6.),
            floating_radius: px(10.),
            floating_handle: px(4.),
            capsule: size(px(176.), px(30.)),
            capsule_gap: px(8.),
            capsule_margin: px(12.),
            pane_min: size(px(160.), px(120.)),
            divider_handle: px(16.),
            tab_track_height: px(34.),
            tab_height: px(30.),
            tab_icon: px(16.),
            bar_button: px(34.),
            bar_inset: px(6.),
            sidebar_header: px(42.),
            sidebar_button: px(28.),
            sidebar_list_top: px(49.),
            sidebar_row_height: px(30.),
            sidebar_row_gap: px(2.),
            sidebar_inset: px(10.),
            sidebar_heading_height: px(25.),
            sidebar_session_gap: px(5.),
            sidebar_host_gap: px(20.),
            sidebar_icon: px(14.),
            sidebar_title_x: px(36.),
            sidebar_footer: px(44.),
        };
        match density {
            Density::Comfortable => comfortable,
            Density::Compact => Self {
                bar_height: px(40.),
                pane_margin: px(0.),
                pane_gap: px(0.),
                pane_radius: px(0.),
                pane_header_inset: px(8.),
                tab_track_height: px(32.),
                tab_height: px(28.),
                tab_icon: px(14.),
                bar_inset: px(4.),
                sidebar_header: px(36.),
                sidebar_list_top: px(38.),
                sidebar_inset: px(6.),
                sidebar_title_x: px(32.),
                ..comfortable
            },
        }
    }
}
