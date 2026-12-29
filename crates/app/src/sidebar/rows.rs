//! Which rows the sidebar has, and where. Only numbers here.

use dinorex_ui::Metrics;
use gpui::{Pixels, px};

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
    fn a_session_moves_with_its_tabs() {
        let (mut placed, _) = place(&[group(2)], &[0], false, &metrics());
        placed[0].move_to(px(10.));
        assert_eq!(placed[0].tabs, [px(37.), px(69.)]);
        placed[0].reorder(&[1, 0], &metrics());
        assert_eq!(placed[0].tabs, [px(69.), px(37.)]);
    }
}
