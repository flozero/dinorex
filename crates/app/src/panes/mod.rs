//! The panes of the tab on screen.
//!
//! [`PaneArea`] follows the layout of the server and draws a frame for each pane. In a frame, the
//! header and the content are views of their own: each draws again only when it changes.

mod capsules;
mod content;
mod divider;
mod drops;
mod ended;
mod floating;
mod header;
mod hold;
mod layers;
mod made;
mod motion;
mod pinch;
pub mod places;
mod surface;
mod tab;
mod unavailable;

pub use layers::{floated_place, new_place};
pub use places::{Places, even_ratios, split_around};

use crate::core::Core;
use crate::drag::{Carried, LIFTED_OPACITY, drag, zone};
use crate::workspace::{Named, Workspace};
use dinorex_ui::settings::ShownWhen;
use dinorex_ui::{HighlightAnimation, Metrics, Motion, Settings, Theme, hairline};
use floating::{Afloat, corners_of, moves_window, placed, rounded};
use gpui::{
    AnyElement, App, Bounds, Context, Corners, Entity, Modifiers, MouseButton, MouseDownEvent,
    Pixels, Size, StyleRefinement, Window, div, prelude::*, px,
};
use gpui_base::motion::transition;
use hold::Hold;
use layers::Layers;
use made::new_ids;
use motion::{Frames, PaneFrame, Target};
use rex_client::{BlockId, LayerId, Made, Session, SessionId, Window as Tab, WindowId};
use std::collections::HashMap;
use std::sync::Arc;
use surface::FloatPlace;
use tab::{Pane, TabPanes};

/// Of the corners of a pane.
type Radii = Corners<Pixels>;

/// Room for the button that opens a folded sidebar, over the header under it.
pub const FOLDED_BUTTON_ROOM: Pixels = px(34.);

/// The room for the panes in the window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Room {
    pub area: Size<Pixels>,
    /// The size the contents take. While a sidebar opens or folds, it is large enough for the
    /// start and for the end, so that terminals change size once.
    content_area: Size<Pixels>,
    /// What the headers leave free in the corners of the area.
    left_corner: Pixels,
    right_corner: Pixels,
}

pub struct PaneArea {
    workspace: Entity<Workspace>,
    /// Whose tabs these are.
    core: Entity<Core>,
    room: Room,
    tabs: Vec<TabPanes>,
    shown: Option<WindowId>,
    /// The tab of the last drawing. Another one shows its panes in place, without motion.
    drawn: Option<WindowId>,
    hold: Option<Hold>,
    hovered_capsule: Option<LayerId>,
    afloat: Option<Afloat>,
    /// How far the fingers of a gesture are, until it has done something.
    pinched: Option<f32>,
}

impl PaneArea {
    pub fn new(workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_in(&workspace, window, |this, _, window, cx| {
            this.follow(window, cx)
        })
        .detach();
        cx.observe(&drag(cx), |this, _, cx| this.follow_carried(cx))
            .detach();
        let core = workspace.read(cx).core().clone();
        let mut this = Self {
            workspace,
            core,
            room: Room::default(),
            tabs: Vec::new(),
            shown: None,
            drawn: None,
            hold: None,
            hovered_capsule: None,
            afloat: None,
            pinched: None,
        };
        this.follow(window, cx);
        this
    }

    /// The window calls it at each drawing, before the panes draw. `last` is the area at the end
    /// of the motion of the sidebar, if there is one.
    pub fn set_room(
        &mut self,
        area: Size<Pixels>,
        last: Size<Pixels>,
        corners: (Pixels, Pixels),
        cx: &mut Context<Self>,
    ) {
        let content_area = match area == last {
            true => area,
            false => self.room.content_area.max(&last),
        };
        self.room = Room {
            area,
            content_area,
            left_corner: corners.0,
            right_corner: corners.1,
        };
        self.workspace
            .update(cx, |workspace, _| workspace.pane_area = area);
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let workspace = self.workspace.clone();
        if workspace.read(cx).core() != &self.core {
            // Another host can have the same ids.
            self.core = workspace.read(cx).core().clone();
            self.tabs.clear();
            self.drawn = None;
            self.hold = None;
            self.hovered_capsule = None;
            self.afloat = None;
        }
        let state = workspace.read(cx).core().read(cx).state().clone();
        let exists = |id: &WindowId| {
            let mut sessions = state.sessions.iter();
            sessions.any(|session: &Arc<Session>| session.window(id).is_some())
        };

        let session = workspace.read(cx).session(cx);
        let found = session
            .as_ref()
            .and_then(|session| Some((session, workspace.read(cx).tab(session)?)))
            .filter(|(_, tab)| !workspace.read(cx).is_elsewhere(&tab.id, cx))
            .map(|(session, tab)| (session, tab, Layers::of(tab)))
            .filter(|(_, _, layers)| !layers.is_empty());
        let shown = found.as_ref().map(|(_, tab, _)| tab.id.clone());

        let rex = workspace.read(cx).core().read(cx).rex().clone();
        let made = |id: &WindowId| rex.made_window(id);
        let open: Vec<_> = self.tabs.iter().map(|tab| tab.id.clone()).collect();
        let Some(ids) = new_ids(&open, exists, shown.as_slice(), made) else {
            return;
        };
        for (old, new) in ids {
            if self.drawn.as_ref() == Some(&old) {
                self.drawn = Some(new.clone());
            }
            if let Some(tab) = self.tab(&old) {
                tab.id = new;
            }
        }

        self.shown = shown;
        // `None`: the keys go where they go now.
        let mut keyboard = Some(None);
        if let Some((session, tab, layers)) = &found {
            if self.tab(&tab.id).is_none() {
                let panes = TabPanes::new(tab.id.clone(), layers.clone());
                self.tabs.push(panes);
            }
            let moved = self.moved_here(&session.id, tab, layers, cx);
            if let Some(panes) = self.tab(&tab.id) {
                panes.arriving.extend(moved);
                let follows = panes.follow(&workspace, &session.id, tab, layers, window, cx);
                keyboard = follows.then(|| panes.keyboard(tab, cx));
            }
        }
        for panes in &mut self.tabs {
            let is_shown = Some(&panes.id) == self.shown.as_ref();
            panes.set_visible(is_shown, window, cx);
            let mut sessions = state.sessions.iter();
            let tab = sessions.find_map(|session| session.window(&panes.id));
            if let Some(tab) = tab.filter(|_| !is_shown) {
                panes.follow_hidden(&rex, &Layers::of(tab), window, cx);
            }
        }
        if let Some(keyboard) = keyboard {
            workspace.update(cx, |workspace, cx| {
                workspace.set_keyboard(keyboard, window, cx)
            });
        }
        self.tabs
            .retain(|tab| exists(&tab.id) || made(&tab.id) == Made::Waiting);
    }

    /// Takes the panes of this tab that were in another one. They keep what they had on screen:
    /// the place in the scrollback, the find bar or copy mode.
    fn moved_here(
        &mut self,
        session: &SessionId,
        tab: &Tab,
        layers: &Layers,
        cx: &App,
    ) -> HashMap<BlockId, Pane> {
        let mut moved = HashMap::new();
        for other in self.tabs.iter_mut().filter(|other| other.id != tab.id) {
            for block in layers.blocks() {
                if let Some(pane) = other.give(block, session, cx) {
                    moved.insert(block.clone(), pane);
                }
            }
        }
        moved
    }

    fn tab(&mut self, id: &WindowId) -> Option<&mut TabPanes> {
        self.tabs.iter_mut().find(|tab| tab.id == *id)
    }

    fn shown_tab(&self) -> Option<&TabPanes> {
        let mut tabs = self.tabs.iter();
        tabs.find(|tab| Some(&tab.id) == self.shown.as_ref())
    }

    /// `around` is the floating window that it is in.
    fn frame(
        &self,
        frame: &PaneFrame,
        around: Option<Bounds<Pixels>>,
        tab: &TabPanes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let pane = tab.pane(&frame.block)?;
        let state = pane.content.read(cx).state().clone();
        let metrics = Metrics::get(cx);
        let settings = Settings::get(cx);
        let surfaces = &Theme::get(cx).surfaces;
        // The terminal fades its colors itself.
        let (fill, border, header_opacity) = match state.focused {
            true => (surfaces.pane, surfaces.pane_border, 1.),
            false => (
                surfaces
                    .pane_inactive
                    .opacity(settings.inactive_surface_opacity),
                surfaces.pane_inactive_border,
                settings.inactive_content_opacity,
            ),
        };
        let bounds = frame.bounds;
        let floats = frame.layer.is_some();
        let radii = match around {
            Some(around) => corners_of(bounds, around, metrics.floating_radius),
            None if floats => Corners::all(metrics.floating_radius),
            None => Corners::all(metrics.pane_radius),
        };
        // The surface under a floating pane has the fill and the edge.
        let fill = match floats {
            true => surfaces.pane.opacity(0.),
            false => fill,
        };
        let header = metrics.pane_header;
        // Hidden, the headers come over the terminals.
        let content_top = match settings.pane_headers {
            _ if floats => header,
            ShownWhen::Always => header,
            _ => px(0.),
        };
        let (left, right) = self.corners(bounds);
        let floating = frame.block.clone();

        let full = StyleRefinement::default().size_full();
        let header_view = div()
            .absolute()
            .left(left)
            .w(frame.header_width - left - right)
            .h(header)
            .opacity(header_opacity)
            .when(floats && !frame.leaving, |header| {
                let press = cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.press_float(&floating, event, window, cx)
                });
                header.on_mouse_down(MouseButton::Left, press)
            })
            .child(pane.header.clone().cached(full.clone()));
        let program = pane.content.read(cx).program_color(cx);
        let program = program.filter(|_| content_top > px(0.));
        let header_fill =
            program.map(|color| div().absolute().top_0().w_full().h(header).bg(color));
        let content = div()
            .absolute()
            .top(content_top)
            .w(frame.content.width)
            .h((frame.content.height - content_top).max(px(0.)))
            .child(pane.content.clone().cached(full));
        let content = match state.focused || frame.leaving {
            true => content,
            // The press only gives the focus. The program does not get it.
            false => content.capture_any_mouse_down(self.press(&frame.block, true, cx)),
        };
        let edge = (metrics.pane_gap > px(0.) && !floats).then(|| {
            div()
                .absolute()
                .inset_0()
                .rounded(metrics.pane_radius)
                .border(hairline(window))
                .border_color(border)
        });
        let core = self.workspace.read(cx).core().read(cx);
        let status = core.state().blocks.get(&state.block);
        let exit_code = status.and_then(|status| status.exit_code);
        let session = core.state().session(&state.session);
        let block = session.and_then(|session| session.block(&state.block));
        let named = Named::Pane(state.session.clone(), state.block.clone());
        let over = match (exit_code, block) {
            (Some(code), _) => Some(ended::ended(&self.workspace, named, code, window, cx)),
            (None, Some(block)) => {
                unavailable::unavailable(&self.workspace, named, block, window, cx)
            }
            (None, None) => None,
        };
        let hovered = pane.header.clone();
        let carried = drag(cx).read(cx).lifted();
        let lifted = match carried.is_some_and(|carried| carried.is_pane(&state.block)) {
            true => LIFTED_OPACITY,
            false => 1.,
        };
        let place = rounded(placed(bounds), radii)
            .id(gpui::SharedString::from(frame.block.to_string()))
            .when(floats, |place| place.occlude())
            .overflow_hidden()
            .opacity(frame.opacity * lifted)
            .bg(fill)
            .child(
                div()
                    .absolute()
                    .size_full()
                    .opacity(frame.content_opacity)
                    .child(content)
                    .children(over)
                    .children(header_fill)
                    .child(header_view),
            )
            .children(edge)
            .children(self.highlight(&state.block, state.focused, radii, window, cx));
        if frame.leaving {
            // Its buttons do nothing any more.
            let cover = div().absolute().inset_0().occlude();
            return Some(place.child(cover).into_any_element());
        }
        let place = place
            .on_hover(move |is_hovered, _, cx| {
                hovered.update(cx, |header, cx| header.set_pane_hovered(*is_hovered, cx))
            })
            .capture_any_mouse_down(self.press_with_keys(&state.block, cx))
            .on_mouse_down(MouseButton::Left, self.press(&frame.block, false, cx));
        let place = place.child(self.drop_target(&state.block, &pane.content, cx));
        let (session, block) = (state.session.clone(), state.block.clone());
        let place = place.on_pinch(cx.listener(move |this, event, window, cx| {
            this.pinch(&session, &block, event, window, cx)
        }));
        let follows = settings_follow_mouse(cx) && !state.focused;
        let block = frame.block.clone();
        Some(
            place
                .when(follows, |place| {
                    place.on_mouse_move(cx.listener(move |this, _, window, cx| {
                        this.focus(&block, window, cx);
                    }))
                })
                .into_any_element(),
        )
    }

    /// What the headers of the panes in the top corners leave free.
    fn corners(&self, pane: Bounds<Pixels>) -> (Pixels, Pixels) {
        let on_top = pane.top() <= px(0.);
        let left = on_top && pane.left() <= px(0.);
        let right = on_top && pane.right() >= self.room.area.width;
        (
            if left { self.room.left_corner } else { px(0.) },
            if right {
                self.room.right_corner
            } else {
                px(0.)
            },
        )
    }

    fn press(
        &self,
        block: &BlockId,
        only: bool,
        cx: &mut Context<Self>,
    ) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + use<> {
        let block = block.clone();
        let this = cx.entity();
        move |_: &MouseDownEvent, window: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| {
                // The palette does not hear of a click that stops here.
                this.workspace
                    .update(cx, |workspace, cx| workspace.close_palette(window, cx));
                this.focus(&block, window, cx);
                this.workspace
                    .update(cx, |workspace, cx| workspace.raise_pane(&block, cx));
            });
            if only {
                cx.stop_propagation();
            }
        }
    }

    /// With Ctrl, the whole pane can be dragged, not only its header. What is under the pointer
    /// gets the press too: it can be a click on a link. With Alt too, a floating window moves.
    fn press_with_keys(
        &self,
        block: &BlockId,
        cx: &mut Context<Self>,
    ) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + use<> {
        let block = block.clone();
        let this = cx.entity();
        move |event: &MouseDownEvent, window: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| {
                this.pressed_with_keys(&block, event, window, cx)
            })
        }
    }

    fn pressed_with_keys(
        &mut self,
        block: &BlockId,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let keys = event.modifiers;
        if event.button != MouseButton::Left {
            return;
        }
        let float = self.float_of(block);
        let is_alone = float.is_some_and(|float| float.places.panes.len() == 1);
        let moves = moves_window(keys);
        if float.is_some() && (moves || (is_alone && keys == Modifiers::control())) {
            self.press_float(block, event, window, cx);
        } else if (moves || keys == Modifiers::control())
            && let Some(session) = self.workspace.read(cx).session(cx)
        {
            self.pick_up(session, block, event, window, cx);
        }
        if moves {
            // The program does not get it.
            self.focus(block, window, cx);
            cx.stop_propagation();
        }
    }

    /// The terminal of a pane that is carried does not hold the mouse any more.
    fn follow_carried(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        self.leave_afloat(cx);
        let Some(Carried::Pane(_, block)) = drag(cx).read(cx).carried().cloned() else {
            return;
        };
        if let Some(pane) = self.tabs.iter().find_map(|tab| tab.pane(&block)) {
            pane.content.update(cx, |content, cx| content.let_go(cx));
        }
    }

    fn focus(&self, block: &BlockId, window: &mut Window, cx: &mut Context<Self>) {
        self.workspace.update(cx, |workspace, cx| {
            workspace.take_focus(window, cx);
            workspace.focus_pane(block, cx);
        });
    }

    /// What the mouse holds follows it at once.
    fn is_moving_by_hand(&self, cx: &App) -> bool {
        let is_carried = drag(cx).read(cx).carried().is_some();
        self.hold.is_some() || (self.afloat.is_some() && is_carried)
    }

    /// Everything to draw, from back to front.
    fn layers(
        &self,
        frames: &Frames,
        tab: &TabPanes,
        target: &Target,
        is_moving: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut layers = Vec::new();
        // Under the window that is carried, over everything else.
        let afloat = self.afloat.as_ref();
        let afloat = afloat.and_then(|afloat| target.float_of(&afloat.block));
        let level = afloat.map_or(u16::MAX, |float| target.level_of_layer(&float.id));
        let preview = self.drop_preview(target, window, cx);
        layers.extend(preview.map(|preview| (level, preview)));
        for frame in &frames.surfaces {
            layers.push((frame.level, self.surface(frame, tab, window, cx)));
        }
        for frame in &frames.panes {
            let mut surfaces = frames.surfaces.iter();
            let around = surfaces.find(|surface| Some(&surface.layer) == frame.layer.as_ref());
            // In front of its window, a zoomed pane is one of its own.
            let around = around.filter(|_| target.front.as_ref() != Some(&frame.block));
            let around = around.map(|around| around.surface.bounds);
            let view = self.frame(frame, around, tab, window, cx);
            layers.extend(view.map(|view| (frame.level, view)));
        }
        layers.extend(self.moving_highlight(&frames.panes, tab, window, cx));
        if !is_moving {
            for (float, divider) in target.dividers() {
                let level = float.map_or(1, |float| target.level_of_layer(&float.id));
                layers.push((level, self.handle(divider, cx)));
            }
            let is_free = |float: &&FloatPlace| {
                let mut panes = float.places.panes.iter();
                !float.is_minimized && !panes.any(|(block, _)| target.front.as_ref() == Some(block))
            };
            for float in target.floats.iter().filter(is_free) {
                let level = target.level_of_layer(&float.id);
                layers.push((level, self.float_edges(float, cx)));
            }
        }
        // What has the same level stays in this order.
        layers.sort_by_key(|(level, _)| *level);
        layers.into_iter().map(|(_, view)| view).collect()
    }

    /// The line around the focused pane, when the user wants one.
    fn highlight(
        &self,
        block: &BlockId,
        focused: bool,
        radii: Radii,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let settings = Settings::get(cx);
        let animation = settings.pane_highlight_animation;
        if !settings.pane_highlight || animation == HighlightAnimation::Move {
            return None;
        }
        let shown = if focused { 1. } else { 0. };
        let shown = match animation {
            HighlightAnimation::Fade => transition(
                format!("highlight {block}"),
                shown,
                Motion::Hover.transition(settings.animation),
                window,
                cx,
            ),
            _ => shown,
        };
        Some(line(radii, cx).inset_0().opacity(shown).into_any_element())
    }

    /// The same line, when it goes from pane to pane.
    fn moving_highlight(
        &self,
        frames: &[PaneFrame],
        tab: &TabPanes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(u16, AnyElement)> {
        let settings = Settings::get(cx);
        if !settings.pane_highlight || settings.pane_highlight_animation != HighlightAnimation::Move
        {
            return None;
        }
        let focused = |frame: &&PaneFrame| {
            let pane = tab.pane(&frame.block);
            pane.is_some_and(|pane| pane.content.read(cx).state().focused)
        };
        let focused = frames.iter().find(focused)?;
        let (bounds, level) = (focused.bounds, focused.level);
        let policy = Motion::PaneSplit.transition(settings.animation);
        let bounds = transition("highlight", bounds, policy, window, cx);
        let metrics = Metrics::get(cx);
        let radius = match focused.layer {
            Some(_) => metrics.floating_radius,
            None => metrics.pane_radius,
        };
        let line = line(Corners::all(radius), cx)
            .left(bounds.left())
            .top(bounds.top())
            .w(bounds.size.width)
            .h(bounds.size.height);
        Some((level, line.into_any_element()))
    }
}

fn settings_follow_mouse(cx: &App) -> bool {
    Settings::get(cx).focus_follows_mouse
}

fn line(radii: Radii, cx: &App) -> gpui::Div {
    let color = Settings::get(cx).pane_highlight_color.color(Theme::get(cx));
    rounded(div(), radii)
        .absolute()
        .border_2()
        .border_color(color.opacity(Settings::get(cx).pane_highlight_opacity))
}

impl Render for PaneArea {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let area = div().relative().size_full();
        let place = self
            .tabs
            .iter()
            .position(|tab| Some(&tab.id) == self.shown.as_ref());
        let Some(place) = place else { return area };
        // Taken out for the time of the drawing, to use the rest of `self` with it.
        let mut tab = self.tabs.swap_remove(place);

        let same_tab = self.drawn.replace(tab.id.clone()).as_ref() == Some(&tab.id);
        let animate = same_tab && !self.is_moving_by_hand(cx);
        tab.place(&self.room, self.capsule_row(cx), &Metrics::get(cx), animate);
        let style = Settings::get(cx).animation;
        let motion = tab.motion.as_mut().expect("just placed");
        let frames = motion.frames(style, window, cx);
        let moving = motion.is_moving();
        let target = motion.target().clone();
        tab.drop_gone();

        let layers = self.layers(&frames, &tab, &target, moving, window, cx);
        let moving = moving || self.room.area != self.room.content_area;
        let asleep = tab.at_rest(moving);
        if !tab.is_told(moving, &asleep) {
            let id = tab.id.clone();
            let this = cx.entity();
            // The panes cannot be told in the middle of a drawing.
            window.defer(cx, move |window, cx| {
                this.update(cx, |this, cx| {
                    if let Some(tab) = this.tab(&id) {
                        tab.set_moving(moving, asleep, window, cx);
                    }
                })
            });
        }
        self.tabs.push(tab);
        let margin = Metrics::get(cx).pane_margin;
        area.children(layers)
            .children(self.follow_hold(cx))
            .child(zone(&cx.entity()).absolute().inset(-margin))
    }
}
