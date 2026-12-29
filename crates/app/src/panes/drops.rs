//! What a release does among the panes.

use super::PaneArea;
use super::content::PaneContent;
use crate::drag::{self, Carried, Target, Zone, drop_area, pane_spot};
use dinorex_ui::{Metrics, Motion, Settings, Theme};
use gpui::{
    AnyElement, Bounds, ClipboardEntry, ClipboardItem, Context, Entity, ExternalItem,
    ExternalPaths, Pixels, Point, Size, Window, div, point, prelude::*,
};
use gpui_base::motion::{Presence, transition};
use rex_client::BlockId;
use std::rc::Rc;

impl PaneArea {
    /// The panes on screen. A zoomed one is alone.
    fn drop_places(&self) -> Option<Vec<(BlockId, Bounds<Pixels>)>> {
        let mut tabs = self.tabs.iter();
        let tab = tabs.find(|tab| Some(&tab.id) == self.shown.as_ref())?;
        let target = tab.motion.as_ref()?.target();
        Some(match &target.zoomed {
            Some(block) => vec![(block.clone(), Bounds::new(Point::default(), target.area))],
            None => target.places.panes.clone(),
        })
    }

    /// Over a pane: it takes files, text and images from other programs.
    pub(super) fn drop_target(
        &self,
        block: &BlockId,
        content: &Entity<PaneContent>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (block, content) = (block.clone(), content.clone());
        let paste = cx.listener(move |this, item: &ClipboardItem, window, cx| {
            this.focus(&block, window, cx);
            let at = window.mouse_position();
            content.update(cx, |content, cx| content.drop_item(item.clone(), at, cx));
        });
        let paste = Rc::new(paste);
        let paste_files = paste.clone();
        let fill = Theme::get(cx).palette.accent.opacity(0.1);
        div()
            .id("drop-target")
            .absolute()
            .inset_0()
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(fill))
            .drag_over::<ExternalItem>(move |style, _, _, _| style.bg(fill))
            .on_drop(move |files: &ExternalPaths, window, cx| {
                let entries = vec![ClipboardEntry::ExternalPaths(files.clone())];
                paste_files(&ClipboardItem { entries }, window, cx);
            })
            .on_drop(move |dropped: &ExternalItem, window, cx| paste(&dropped.0, window, cx))
    }

    /// The part of the area that a release would fill. It glides from one place to the next.
    pub(super) fn drop_preview(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let state = drag::drag(cx).read(cx);
        let Target::Panes(spot) = state.target_in(window.window_handle().window_id())? else {
            return None;
        };
        let count = state.count();
        let metrics = Metrics::get(cx);
        let places = self.drop_places()?;
        let bounds = drag::preview(spot, &places, self.room.area, metrics.pane_gap)?;
        let style = Settings::get(cx).animation;
        let policy = Motion::PaneMove.transition(style);
        let bounds = transition(format!("drop-{count}"), bounds, policy, window, cx);
        let shown = Presence::new(format!("drop-shown-{count}"), true)
            .transition(Motion::Hover.transition(style))
            .sample(window, cx)
            .progress;
        let preview = drop_area(cx)
            .left(bounds.left())
            .top(bounds.top())
            .w(bounds.size.width)
            .h(bounds.size.height)
            .rounded(metrics.pane_radius)
            .opacity(shown);
        Some(preview.into_any_element())
    }
}

impl Zone for PaneArea {
    /// The zone has the margins around the panes too.
    fn aim(&mut self, at: Point<Pixels>, _: Size<Pixels>, cx: &mut Context<Self>) {
        let Some(places) = self.drop_places() else {
            return;
        };
        let margin = Metrics::get(cx).pane_margin;
        let at = at - point(margin, margin);
        let carried = drag::drag(cx).read(cx).carried().cloned();
        let has = |pane: &BlockId| places.iter().any(|(block, _)| block == pane);
        let held = match &carried {
            Some(Carried::Pane(_, pane)) => Some(pane).filter(|pane| has(pane)),
            _ => None,
        };
        let spot = pane_spot(&places, self.room.area, at, held);
        self.workspace.update(cx, |workspace, cx| {
            workspace.aim(spot.map(Target::Panes), None, cx)
        });
    }
}
