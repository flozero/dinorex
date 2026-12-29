//! What a release does among the panes.

use super::PaneArea;
use super::content::PaneContent;
use super::floating::{docks, dropped_at};
use super::layers::{place, share};
use super::motion::Target as Placed;
use super::surface::FloatPlace;
use crate::drag::{self, Carried, PaneSpot, Target, Zone, drop_area, pane_spot};
use dinorex_ui::{Metrics, Motion, Settings, Theme};
use gpui::{
    AnyElement, App, Bounds, ClipboardEntry, ClipboardItem, Context, Entity, ExternalItem,
    ExternalPaths, Pixels, Point, Size, Window, div, point, prelude::*,
};
use gpui_base::motion::{Presence, transition};
use rex_client::BlockId;
use std::rc::Rc;

/// Panes side by side.
struct DropPlaces {
    panes: Vec<(BlockId, Bounds<Pixels>)>,
    /// `None` in a floating window.
    area: Option<Size<Pixels>>,
}

impl PaneArea {
    /// The panes that can take something there: the ones of the window under the pointer. A
    /// zoomed one is alone.
    fn drop_places(&self, at: Point<Pixels>, held: Option<&BlockId>) -> Option<DropPlaces> {
        let target = self.shown_tab()?.motion.as_ref()?.target();
        let whole = Bounds::new(Point::default(), target.area);
        if let Some(front) = &target.front {
            return Some(DropPlaces {
                panes: vec![(front.clone(), whole)],
                area: None,
            });
        }
        // A window with only the carried pane is not a place for it.
        let is_held = |float: &FloatPlace| match float.places.panes.as_slice() {
            [(block, _)] => Some(block) == held,
            _ => false,
        };
        let mut floats = target.floats.iter().rev();
        let float = floats
            .find(|float| !float.is_minimized && !is_held(float) && float.bounds.contains(&at));
        Some(match (float, &target.zoomed) {
            (Some(float), _) => DropPlaces {
                panes: float.places.panes.clone(),
                area: None,
            },
            (None, Some(zoomed)) => DropPlaces {
                panes: vec![(zoomed.clone(), whole)],
                area: Some(target.area),
            },
            (None, None) => DropPlaces {
                panes: target.places.panes.clone(),
                area: Some(target.area),
            },
        })
    }

    /// The place that a spot of `drop_places` takes.
    fn place_of_spot(target: &Placed, spot: &PaneSpot, gap: Pixels) -> Option<Bounds<Pixels>> {
        let whole = Bounds::new(Point::default(), target.area);
        let pane = match spot {
            PaneSpot::Swap(block) | PaneSpot::Beside(block, _) => block,
            PaneSpot::Along(_) => return drag::preview(spot, &[], target.area, gap),
        };
        let is_zoomed = [&target.front, &target.zoomed].contains(&&Some(pane.clone()));
        let bounds = if is_zoomed {
            whole
        } else {
            target.place_of(pane)?
        };
        drag::preview(spot, &[(pane.clone(), bounds)], target.area, gap)
    }

    /// Where the carried pane would float. It must come from the layout of the tab on screen, and
    /// leave another pane there.
    fn float_spot(&self, pane: &BlockId, at: Point<Pixels>, cx: &App) -> Option<Target> {
        let target = self.shown_tab()?.motion.as_ref()?.target();
        let bounds = target.places.of(pane)?;
        if target.places.panes.len() < 2 {
            return None;
        }
        let header = Metrics::get(cx).pane_header;
        let bounds = dropped_at(bounds, at, target.area, header);
        Some(Target::Float(share(bounds, target.area)))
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
        places: &Placed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let state = drag::drag(cx).read(cx);
        let count = state.count();
        let metrics = Metrics::get(cx);
        let bounds = match state.target_in(window.window_handle().window_id())? {
            Target::Panes(spot) => Self::place_of_spot(places, spot, metrics.pane_gap)?,
            Target::Float(bounds) => place(*bounds, self.room.area, metrics.pane_min),
            _ => return None,
        };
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
        let margin = Metrics::get(cx).pane_margin;
        let at = at - point(margin, margin);
        let state = drag::drag(cx).read(cx);
        let (carried, keys) = (state.carried().cloned(), state.modifiers());
        let pane = match &carried {
            Some(Carried::Pane(_, pane)) => Some(pane),
            _ => None,
        };
        let is_afloat = self.move_afloat(cx);
        let float = pane.filter(|_| keys.alt && !is_afloat);
        let target = match float {
            Some(pane) => self.float_spot(pane, at, cx),
            None if is_afloat && !docks(keys) => Some(Target::Here),
            None => self.spot(at, pane, is_afloat).map(Target::Panes),
        };
        // Released over nothing, a floating window stays where it is.
        let target = target.or(is_afloat.then_some(Target::Here));
        self.workspace
            .update(cx, |workspace, cx| workspace.aim(target, None, cx));
    }
}

impl PaneArea {
    /// A floating window only docks: it does not take the place of a pane.
    fn spot(&self, at: Point<Pixels>, pane: Option<&BlockId>, is_afloat: bool) -> Option<PaneSpot> {
        let places = self.drop_places(at, pane)?;
        let target = self.shown_tab()?.motion.as_ref()?.target();
        let held = pane.filter(|pane| !is_afloat && target.place_of(pane).is_some());
        pane_spot(&places.panes, places.area, at, held)
    }
}
