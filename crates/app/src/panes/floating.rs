//! The floating windows: what is under their panes, their edges, and the drags that move them.

use super::hold::Hold;
use super::layers::{goes_along, moved, resized, share};
use super::surface::{FloatPlace, SurfaceFrame};
use super::tab::TabPanes;
use super::{PaneArea, Radii};
use crate::drag::{Carried, drag};
use crate::edges::{self, EDGES};
use crate::reorder;
use crate::workspace::Named;
use dinorex_ui::{Elevation, Metrics, Theme, hairline};
use gpui::{
    AnyElement, Bounds, Context, Corners, CursorStyle, Div, MouseButton, MouseDownEvent, Pixels,
    Point, ResizeEdge, SharedString, Window, div, prelude::*, px,
};
use rex_client::{BlockId, Session};
use std::sync::Arc;

pub struct FloatDrag {
    /// A pane of the window: the id of the window can change on the way.
    block: BlockId,
    /// `None`: the whole window moves.
    edge: Option<ResizeEdge>,
    start: Bounds<Pixels>,
    pressed_at: Point<Pixels>,
    has_moved: bool,
}

impl FloatDrag {
    pub fn cursor(&self) -> CursorStyle {
        match self.edge {
            Some(edge) => edges::cursor(edge),
            None => CursorStyle::ClosedHand,
        }
    }

    pub(super) fn put_back(&self, area: &mut PaneArea, cx: &mut Context<PaneArea>) {
        if self.has_moved {
            area.put_float(&self.block, self.start, cx);
        }
    }
}

/// A floating pane that the global drag carries, and where its window was.
pub struct Afloat {
    pub block: BlockId,
    start: Bounds<Pixels>,
}

impl PaneArea {
    /// The floating window of a pane on screen.
    pub(super) fn float_of(&self, block: &BlockId) -> Option<&FloatPlace> {
        self.shown_tab()?.motion.as_ref()?.target().float_of(block)
    }

    fn put_float(&mut self, block: &BlockId, bounds: Bounds<Pixels>, cx: &mut Context<Self>) {
        let Some(layer) = self.float_of(block).map(|float| float.id.clone()) else {
            return;
        };
        let bounds = share(bounds, self.room.area);
        self.workspace.update(cx, |workspace, cx| {
            workspace.place_layer(&layer, bounds, cx)
        });
    }

    /// A press on the header of a floating pane, or on any part of it with the keys for that. A
    /// window with one pane can become a tab, or go back into the layout: `drag` carries it.
    pub(super) fn press_float(
        &mut self,
        block: &BlockId,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.workspace.read(cx).session(cx) else {
            return;
        };
        if event.click_count == 2 {
            return self.workspace.update(cx, |workspace, cx| {
                workspace.toggle_zoom(&session.id, block, cx)
            });
        }
        let Some(target) = self.shown_tab().and_then(|tab| tab.motion.as_ref()) else {
            return;
        };
        let target = target.target();
        let Some(float) = target.float_of(block) else {
            return;
        };
        if event.click_count != 1 || target.front.as_ref() == Some(block) {
            return;
        }
        let start = float.bounds;
        if float.places.panes.len() > 1 {
            self.hold_float(block, None, start, event, cx);
            return;
        }
        self.afloat = Some(Afloat {
            block: block.clone(),
            start,
        });
        self.pick_up(session, block, event, window, cx);
    }

    /// The whole pane is carried from now on, if the pointer moves.
    pub(super) fn pick_up(
        &self,
        session: Arc<Session>,
        block: &BlockId,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let carried = Carried::Pane(session.id.clone(), block.clone());
        self.workspace.update(cx, |workspace, cx| {
            let load = workspace.load(carried, event.position, cx);
            drag(cx).update(cx, |drag, cx| drag.press(load, window, cx));
        });
    }

    fn hold_float(
        &mut self,
        block: &BlockId,
        edge: Option<ResizeEdge>,
        start: Bounds<Pixels>,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        self.hold = Some(Hold::Float(FloatDrag {
            block: block.clone(),
            edge,
            start,
            pressed_at: event.position,
            has_moved: false,
        }));
        cx.notify();
    }

    pub(super) fn drag_float(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(Hold::Float(drag)) = &mut self.hold else {
            return;
        };
        let by = at - drag.pressed_at;
        if !drag.has_moved {
            if !reorder::is_drag(by) {
                return;
            }
            drag.has_moved = true;
            drag.edge = drag.edge.filter(|edge| !goes_along(*edge, by));
        }
        let (block, start) = (drag.block.clone(), drag.start);
        let area = self.room.area;
        let bounds = match drag.edge {
            Some(edge) => resized(start, edge, by, area, Metrics::get(cx).pane_min),
            None => moved(start, by, area),
        };
        self.put_float(&block, bounds, cx);
    }

    /// Moves the floating window that `drag` carries over the panes. False when it carries
    /// something else.
    pub(super) fn move_afloat(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(afloat) = &self.afloat else {
            return false;
        };
        let state = drag(cx);
        let carried = state.read(cx).carried();
        if !carried.is_some_and(|carried| carried.is_pane(&afloat.block)) {
            return false;
        }
        let Some(by) = state.read(cx).moved() else {
            return false;
        };
        let (block, start) = (afloat.block.clone(), afloat.start);
        self.put_float(&block, moved(start, by, self.room.area), cx);
        state.update(cx, |drag, _| drag.stay_in_place());
        true
    }

    /// Escape: the floating window that `drag` carries goes back, wherever the pointer is.
    pub(super) fn put_back_afloat(&mut self, cx: &mut Context<Self>) {
        let state = drag(cx);
        let carried = state.read(cx).carried();
        let is_ours = |afloat: &mut Afloat| carried.is_some_and(|it| it.is_pane(&afloat.block));
        if let Some(afloat) = self.afloat.take_if(is_ours) {
            self.put_float(&afloat.block, afloat.start, cx);
        }
    }

    /// The drag has ended: a window that was not released goes back.
    pub(super) fn leave_afloat(&mut self, cx: &mut Context<Self>) {
        let state = drag(cx).read(cx);
        let is_returning = state.is_returning();
        if state.is_held() && !is_returning {
            return;
        }
        if let Some(afloat) = self.afloat.take().filter(|_| is_returning) {
            self.put_float(&afloat.block, afloat.start, cx);
        }
    }

    /// The fill and the shadow under the panes, and the capsule they become.
    pub(super) fn surface(
        &self,
        frame: &SurfaceFrame,
        tab: &TabPanes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let surface = frame.surface;
        let id = SharedString::from(format!("surface {}", frame.layer));
        let hovered = window.use_keyed_state(id.clone(), cx, |_, _| false);
        let is_lifted = *hovered.read(cx) && surface.capsule == 1.;
        let theme = Theme::get(cx);
        let surfaces = &theme.surfaces;
        let shadow = |elevation: Elevation, opacity: f32| {
            let shadows = elevation.shadows(theme.dark, hairline(window));
            let shadow = div().absolute().inset_0().rounded(surface.radius);
            shadow.opacity(opacity).shadow(shadows)
        };
        let as_capsule = match is_lifted {
            true => Elevation::Popup,
            false => Elevation::Capsule,
        };
        let shadows = [
            shadow(Elevation::Pane, 1. - surface.capsule),
            shadow(as_capsule, surface.capsule),
        ];
        let fill = surfaces.pane.alpha(1.);
        let fill = fill.blend(surfaces.capsule.alpha(surface.capsule));
        let edge = surfaces.pane_border.opacity(1. - surface.capsule);
        let edge = edge.blend(surfaces.capsule_edge.opacity(surface.capsule));
        let body = div()
            .absolute()
            .inset_0()
            .rounded(surface.radius)
            .overflow_hidden()
            .bg(fill)
            .border(hairline(window))
            .border_color(edge);
        let mut floats = tab.layers().floats.iter();
        let float = floats.find(|float| float.id == frame.layer);
        let capsule = float
            .filter(|_| surface.capsule > 0.)
            .and_then(|float| self.capsule(frame, float, cx));
        placed(surface.bounds)
            .id(id)
            .opacity(surface.opacity)
            .on_hover(move |is_hovered, _, cx| {
                hovered.update(cx, |hovered, cx| {
                    *hovered = *is_hovered;
                    cx.notify();
                })
            })
            .children(shadows)
            .child(body.children(capsule))
            .occlude()
            .into_any_element()
    }

    /// What resizes a floating window, around it.
    pub(super) fn float_edges(&self, float: &FloatPlace, cx: &mut Context<Self>) -> AnyElement {
        let grip = Metrics::get(cx).floating_handle;
        let bounds = float.bounds;
        let first = float.places.panes.first();
        let zones = first.into_iter().flat_map(|(block, _)| {
            let zone = |edge| edges::zone(edge, px(0.), grip).occlude();
            EDGES.map(|edge| (edge, zone(edge), block.clone()))
        });
        let zones: Vec<_> = zones
            .map(|(edge, zone, block)| {
                let pane = block.clone();
                let press = cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.hold_float(&block, Some(edge), bounds, event, cx);
                });
                let menu = cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.workspace.update(cx, |workspace, cx| {
                        let Some(session) = workspace.session_id().cloned() else {
                            return;
                        };
                        let named = Named::Pane(session, pane.clone());
                        workspace.open_menu(named, event.position, window, cx)
                    });
                });
                zone.on_mouse_down(MouseButton::Left, press)
                    .on_mouse_down(MouseButton::Right, menu)
            })
            .collect();
        placed(bounds).children(zones).into_any_element()
    }
}

/// An empty element there.
pub fn placed(bounds: Bounds<Pixels>) -> Div {
    div()
        .absolute()
        .left(bounds.left())
        .top(bounds.top())
        .w(bounds.size.width)
        .h(bounds.size.height)
}

pub fn rounded<E: Styled>(element: E, radii: Radii) -> E {
    element
        .rounded_tl(radii.top_left)
        .rounded_tr(radii.top_right)
        .rounded_br(radii.bottom_right)
        .rounded_bl(radii.bottom_left)
}

/// The corners of a pane that are corners of its window.
pub fn corners_of(pane: Bounds<Pixels>, window: Bounds<Pixels>, radius: Pixels) -> Radii {
    let is_near = |one: Pixels, two: Pixels| (one - two).abs() < px(1.);
    let left = is_near(pane.left(), window.left());
    let right = is_near(pane.right(), window.right());
    let top = is_near(pane.top(), window.top());
    let bottom = is_near(pane.bottom(), window.bottom());
    let round = |is_corner: bool| if is_corner { radius } else { px(0.) };
    Corners {
        top_left: round(top && left),
        top_right: round(top && right),
        bottom_right: round(bottom && right),
        bottom_left: round(bottom && left),
    }
}

/// Where a pane of the layout would float if it was released here, by its header.
pub fn dropped_at(
    pane: Bounds<Pixels>,
    at: Point<Pixels>,
    area: gpui::Size<Pixels>,
    header: Pixels,
) -> Bounds<Pixels> {
    let size = super::layers::floated_size(pane, area);
    let origin = at - gpui::point(size.width / 2., header / 2.);
    moved(Bounds::new(origin, size), Point::default(), area)
}

/// Whether these keys move a floating window from any part of it.
pub fn moves_window(keys: gpui::Modifiers) -> bool {
    keys.control && keys.alt && !keys.shift && !keys.platform
}

/// Whether a floating window that is carried goes back into the layout.
pub fn docks(keys: gpui::Modifiers) -> bool {
    keys.control && !keys.alt
}

#[cfg(test)]
mod tests {
    use super::super::places::tests::at;
    use super::*;

    #[test]
    fn only_the_corners_of_the_window_are_round() {
        let window = at(100., 100., 400., 300.);
        let round = px(10.);
        let left = corners_of(at(100., 100., 200., 300.), window, round);
        assert_eq!((left.top_left, left.bottom_left), (round, round));
        assert_eq!((left.top_right, left.bottom_right), (px(0.), px(0.)));
        let alone = corners_of(window, window, round);
        assert_eq!(alone, Corners::all(round));
    }

    #[test]
    fn a_dropped_pane_has_the_pointer_on_its_header() {
        let area = gpui::size(px(1000.), px(600.));
        let place = dropped_at(
            at(0., 0., 500., 600.),
            gpui::point(px(500.), px(100.)),
            area,
            px(30.),
        );
        assert_eq!(place.center().x, px(500.));
        assert_eq!(place.top(), px(85.));
        let corner = gpui::point(px(999.), px(599.));
        let place = dropped_at(at(0., 0., 500., 600.), corner, area, px(30.));
        assert!(place.right() <= px(1000.) && place.bottom() <= px(600.));
    }

    #[test]
    fn the_keys_of_a_drag_say_what_it_does() {
        let control = gpui::Modifiers::control();
        let both = gpui::Modifiers {
            alt: true,
            ..control
        };
        assert!(moves_window(both) && !docks(both));
        assert!(docks(control) && !moves_window(control));
        assert!(!docks(gpui::Modifiers::default()));
    }
}
