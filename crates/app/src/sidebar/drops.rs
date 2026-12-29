//! What a release does in the sidebar.

use super::Sidebar;
use super::list::Listed;
use super::rows::{Placed, place, spot_at};
use crate::drag::{LINE, Target, Zone, drag, drop_area, drop_line, edge_push};
use dinorex_ui::Metrics;
use gpui::{AnyElement, App, Context, Pixels, Point, Size, Window, prelude::*, px};
use rex_client::WindowId;

impl Zone for Sidebar {
    fn aim(&mut self, at: Point<Pixels>, _: Size<Pixels>, cx: &mut Context<Self>) {
        let metrics = Metrics::get(cx);
        let filter = self.workspace.read(cx).filter_text(cx);
        let listed = self.listed(cx);
        let groups = self.groups(self.workspace.read(cx).core(), &listed, &filter, cx);
        let order: Vec<_> = (0..groups.len()).collect();
        let (placed, _) = place(&groups, &order, !filter.is_empty(), &metrics);
        let y = at.y - metrics.sidebar_list_top - self.scroll.offset().y;
        let y = match self.rows_of_current(cx) {
            // The rows of another host take nothing.
            Some(rows) if !rows.contains(&y) => return,
            Some(rows) => y - rows.start,
            None => y,
        };
        // The header is above the first session.
        let Some((index, spot)) = spot_at(&placed, y.max(px(0.)), &metrics) else {
            return;
        };
        let session = &listed[index].session;
        // A filter hides tabs: only their session is sure.
        let spot = spot.filter(|_| filter.is_empty());
        self.workspace.update(cx, |workspace, cx| match spot {
            Some(spot) => {
                let tabs: Vec<_> = session.windows.iter().map(|tab| tab.id.clone()).collect();
                workspace.aim_at_tabs(&session.id, &tabs, spot, cx)
            }
            None => workspace.aim([Target::Session(session.id.clone())], None, cx),
        });
    }

    fn scroll_near(&mut self, at: Point<Pixels>, zone: Size<Pixels>) -> bool {
        let view = self.scroll.bounds().size.height;
        // The list is between the header and the footer, and both are small.
        let push = edge_push(at.y - (zone.height - view) / 2., view);
        let mut offset = self.scroll.offset();
        let y = (offset.y - push)
            .max(-self.scroll.max_offset().y)
            .min(px(0.));
        let has_scrolled = y != offset.y;
        offset.y = y;
        self.scroll.set_offset(offset);
        has_scrolled
    }
}

impl Sidebar {
    /// Where a release would put what the mouse carries.
    pub(super) fn drop_mark(
        &self,
        listed: &[Listed],
        placed: &[Placed],
        width: Pixels,
        window: &Window,
        cx: &App,
    ) -> Option<AnyElement> {
        let metrics = Metrics::get(cx);
        let state = drag(cx).read(cx);
        let target = state.target_in(window.window_handle().window_id())?;
        let (Target::Tab(id, _) | Target::Gap(id, _) | Target::Session(id)) = target else {
            return None;
        };
        let index = listed.iter().position(|listed| listed.session.id == *id)?;
        let (tabs, placed) = (&listed[index].tabs, &placed[index]);
        let place = |id: &WindowId| tabs.iter().position(|tab| tab.id == *id);
        let row = |y: Pixels, height: Pixels| drop_area(cx).top(y).h(height).rounded(height / 2.);
        let mark = match target {
            Target::Tab(_, tab) => row(placed.tabs[place(tab)?], metrics.sidebar_row_height),
            Target::Gap(_, before) => {
                let gap = before.as_ref().and_then(place).unwrap_or(tabs.len());
                let step = metrics.sidebar_row_height + metrics.sidebar_row_gap;
                let y = placed.first_tab(&metrics) + step * gap as f32;
                let y = y - (metrics.sidebar_row_gap + LINE) / 2.;
                drop_line(cx).top(y).h(LINE)
            }
            _ => row(placed.heading, metrics.sidebar_heading_height),
        };
        let mark = mark
            .left(metrics.sidebar_inset)
            .w(width - metrics.sidebar_inset * 2.);
        Some(mark.into_any_element())
    }
}
