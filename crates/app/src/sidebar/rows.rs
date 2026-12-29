//! Which rows the sidebar has, and where. Only numbers here.

use super::FADE;
use crate::drag::{Spot, spot};
use dinorex_ui::Metrics;
use gpui::{Pixels, px};
use std::ops::Range;

/// What the list knows of a session to place its rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub collapsed: bool,
    /// Whether each tab passes the filter.
    pub tabs: Vec<bool>,
    /// Whether the session itself passes it.
    pub shown: bool,
}

/// Where the rows of one session go, from the top of the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub heading: Pixels,
    /// The place of each tab. A hidden one waits under its heading, to slide out from there.
    pub tabs: Vec<Pixels>,
    pub visible: Vec<bool>,
    pub shown: bool,
    /// Heading and tabs together.
    pub height: Pixels,
    pub held: Held,
}

/// What the mouse drags in a session.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Held {
    #[default]
    Nothing,
    Tab(usize),
    All,
}

impl Placed {
    /// Moves the heading there, and the tabs with it.
    pub fn move_to(&mut self, heading: Pixels) {
        let shift = heading - self.heading;
        self.heading = heading;
        self.tabs.iter_mut().for_each(|tab| *tab += shift);
    }

    pub fn first_tab(&self, metrics: &Metrics) -> Pixels {
        self.heading + metrics.sidebar_heading_height + metrics.sidebar_row_gap
    }

    /// Puts the tabs in this order, when all of them are visible.
    pub fn reorder(&mut self, order: &[usize], metrics: &Metrics) {
        let first = self.first_tab(metrics);
        let step = metrics.sidebar_row_height + metrics.sidebar_row_gap;
        for (place, &tab) in order.iter().enumerate() {
            self.tabs[tab] = first + step * place as f32;
        }
    }
}

/// The session at this height, and the place among its tabs. `None` on its name, or when its tabs
/// are hidden. After the last session, it is the end of it.
pub fn spot_at(placed: &[Placed], y: Pixels, metrics: &Metrics) -> Option<(usize, Option<Spot>)> {
    let mut above = placed.iter().enumerate().rev();
    let (index, placed) = above.find(|(_, placed)| placed.shown && placed.heading <= y)?;
    let first = placed.first_tab(metrics);
    let tabs = placed.visible.iter().filter(|visible| **visible).count();
    let step = metrics.sidebar_row_height + metrics.sidebar_row_gap;
    let is_on_tabs = y >= first && tabs > 0;
    Some((index, is_on_tabs.then(|| spot(y - first, step, tabs))))
}

/// Places every session in this order, and gives the height of the whole list. A filter opens
/// the collapsed sessions, or their matches would stay hidden.
pub fn place(
    groups: &[Group],
    order: &[usize],
    filtering: bool,
    metrics: &Metrics,
) -> (Vec<Placed>, Pixels) {
    let mut placed = vec![None; groups.len()];
    let mut y = px(0.);
    for &index in order {
        let group = &groups[index];
        let heading = y;
        let start = heading + metrics.sidebar_heading_height + metrics.sidebar_row_gap;
        let step = metrics.sidebar_row_height + metrics.sidebar_row_gap;
        let open = group.shown && (filtering || !group.collapsed);
        let visible: Vec<bool> = group.tabs.iter().map(|matches| open && *matches).collect();
        let mut next = start;
        let mut tabs = Vec::with_capacity(visible.len());
        for visible in &visible {
            tabs.push(if *visible { next } else { heading });
            if *visible {
                next += step;
            }
        }
        let height = match group.shown {
            true => next - heading - metrics.sidebar_row_gap,
            false => px(0.),
        };
        if group.shown {
            y += height + metrics.sidebar_session_gap;
        }
        placed[index] = Some(Placed {
            heading,
            tabs,
            visible,
            shown: group.shown,
            height,
            held: Held::Nothing,
        });
    }
    let placed = placed.into_iter().flatten().collect();
    (placed, (y - metrics.sidebar_session_gap).max(px(0.)))
}

/// Where the sessions of each host start, from the height of the ones of each host. Each host has
/// a heading over them.
pub fn place_hosts(heights: &[Pixels], metrics: &Metrics) -> Vec<Pixels> {
    let mut y = px(0.);
    let place = |height: &Pixels| {
        let start = y + metrics.sidebar_heading_height + metrics.sidebar_row_gap;
        y = start + *height + metrics.sidebar_host_gap;
        start
    };
    heights.iter().map(place).collect()
}

/// How far to scroll a list of this height to see the whole row, clear of the faded edges.
pub fn reveal(row: Range<Pixels>, list: Pixels, scrolled: Pixels) -> Pixels {
    let lowest = (row.start - FADE).max(px(0.));
    let highest = row.end + FADE - list;
    scrolled.max(highest).min(lowest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dinorex_ui::Density;

    fn group(tabs: usize) -> Group {
        Group {
            collapsed: false,
            tabs: vec![true; tabs],
            shown: true,
        }
    }

    fn metrics() -> Metrics {
        Metrics::new(Density::Comfortable)
    }

    #[test]
    fn sessions_follow_each_other() {
        let (placed, height) = place(&[group(2), group(1)], &[0, 1], false, &metrics());
        assert_eq!(placed[0].tabs, [px(27.), px(59.)]);
        assert_eq!(placed[0].height, px(89.));
        assert_eq!(placed[1].heading, px(94.));
        assert_eq!(height, px(94. + 57.));
    }

    #[test]
    fn a_collapsed_session_is_only_its_heading() {
        let collapsed = Group {
            collapsed: true,
            ..group(3)
        };
        let (placed, height) = place(std::slice::from_ref(&collapsed), &[0], false, &metrics());
        assert_eq!(height, metrics().sidebar_heading_height);
        assert_eq!(placed[0].visible, [false; 3]);
        let (placed, _) = place(&[collapsed], &[0], true, &metrics());
        assert_eq!(placed[0].visible, [true; 3], "a filter opens it");
    }

    #[test]
    fn the_filter_leaves_no_holes() {
        let mut first = group(3);
        first.tabs[1] = false;
        let hidden = Group {
            shown: false,
            ..group(1)
        };
        let (placed, _) = place(&[hidden, first], &[0, 1], true, &metrics());
        assert_eq!(placed[1].heading, px(0.));
        assert_eq!(placed[1].tabs[2], px(59.));
    }

    #[test]
    fn the_order_can_change_during_a_drag() {
        let (placed, _) = place(&[group(1), group(1)], &[1, 0], false, &metrics());
        assert_eq!(placed[1].heading, px(0.));
        assert_eq!(placed[0].heading, px(62.));
    }

    #[test]
    fn a_drop_goes_to_the_session_under_it() {
        let folded = Group {
            collapsed: true,
            ..group(2)
        };
        let metrics = metrics();
        let (placed, height) = place(&[group(2), folded, group(1)], &[0, 1, 2], false, &metrics);
        let at = |y: Pixels| spot_at(&placed, y, &metrics);
        assert_eq!(at(px(-5.)), None);
        assert_eq!(at(px(5.)), Some((0, None)));
        let middle = placed[0].tabs[1] + metrics.sidebar_row_height / 2.;
        assert_eq!(at(middle).unwrap().1.unwrap().on, Some(1));
        assert_eq!(at(placed[1].heading + px(5.)), Some((1, None)));
        let end = Spot { gap: 1, on: None };
        assert_eq!(at(height + px(300.)), Some((2, Some(end))));
    }

    #[test]
    fn a_session_moves_with_its_tabs() {
        let (mut placed, _) = place(&[group(2)], &[0], false, &metrics());
        placed[0].move_to(px(10.));
        assert_eq!(placed[0].tabs, [px(37.), px(69.)]);
        placed[0].reorder(&[1, 0], &metrics());
        assert_eq!(placed[0].tabs, [px(69.), px(37.)]);
    }

    #[test]
    fn hosts_follow_each_other() {
        let tops = place_hosts(&[px(100.), px(30.)], &metrics());
        assert_eq!(tops, [px(27.), px(27. + 100. + 20. + 27.)]);
    }

    #[test]
    fn the_list_scrolls_only_to_a_row_that_is_hidden() {
        let list = px(200.);
        let to = |top: f32, scrolled: f32| reveal(px(top)..px(top + 30.), list, px(scrolled));
        assert_eq!(to(100., 0.), px(0.), "it is on screen");
        assert_eq!(to(300., 0.), px(148.), "below");
        assert_eq!(to(300., 290.), px(282.), "under the fade of the top");
        assert_eq!(to(10., 120.), px(0.), "the first row");
    }
}
