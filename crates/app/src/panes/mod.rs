//! The panes of the tab on screen.
//!
//! [`PaneArea`] follows the layout of the server and draws a frame for each pane. In a frame, the
//! header and the content are views of their own: each draws again only when it changes.

mod content;
mod divider;
mod drops;
mod ended;
mod header;
mod made;
mod motion;
pub mod places;
mod tab;
mod unavailable;

pub use places::{Places, even_ratios, split_around};

use crate::core::Core;
use crate::drag::{Carried, LIFTED_OPACITY, drag, zone};
use crate::workspace::{Named, Workspace};
use dinorex_ui::settings::ShownWhen;
use dinorex_ui::{HighlightAnimation, Metrics, Motion, Settings, Theme, hairline};
use divider::Drag;
use gpui::{
    AnyElement, App, Bounds, Context, Entity, Modifiers, MouseButton, MouseDownEvent, Pixels, Size,
    StyleRefinement, Window, div, prelude::*, px,
};
use gpui_base::motion::transition;
use made::new_ids;
use motion::PaneFrame;
use rex_client::{BlockId, Made, Node, Session, SessionId, Window as Tab, WindowId};
use std::collections::HashMap;
use std::sync::Arc;
use tab::{Pane, TabPanes};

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
    drag: Option<Drag>,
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
            drag: None,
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
            self.drag = None;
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
            .and_then(|(session, tab)| Some((session, tab, tab.tiled()?.layout.as_ref()?)));
        let shown = found.map(|(_, tab, _)| tab.id.clone());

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
        if let Some((session, tab, layout)) = found {
            if self.tab(&tab.id).is_none() {
                let panes = TabPanes::new(tab.id.clone(), layout.clone());
                self.tabs.push(panes);
            }
            let moved = self.moved_here(&session.id, tab, layout, cx);
            if let Some(panes) = self.tab(&tab.id) {
                panes.arriving.extend(moved);
                let follows = panes.follow(&workspace, &session.id, tab, layout, window, cx);
                keyboard = follows.then(|| panes.keyboard(tab, cx));
            }
        }
        for panes in &mut self.tabs {
            let is_shown = Some(&panes.id) == self.shown.as_ref();
            panes.set_visible(is_shown, window, cx);
            let mut sessions = state.sessions.iter();
            let tab = sessions.find_map(|session| session.window(&panes.id));
            if !is_shown && let Some(layout) = tab.and_then(|tab| tab.tiled()?.layout.as_ref()) {
                panes.follow_hidden(&rex, layout, window, cx);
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
        layout: &Node,
        cx: &App,
    ) -> HashMap<BlockId, Pane> {
        let mut moved = HashMap::new();
        for other in self.tabs.iter_mut().filter(|other| other.id != tab.id) {
            for block in layout.blocks() {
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

    fn frame(
        &self,
        frame: &PaneFrame,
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
        let header = metrics.pane_header;
        // Hidden, the headers come over the terminals.
        let content_top = match settings.pane_headers {
            ShownWhen::Always => header,
            _ => px(0.),
        };
        let (left, right) = self.corners(bounds);

        let full = StyleRefinement::default().size_full();
        let header_view = div()
            .absolute()
            .left(left)
            .w(frame.header_width - left - right)
            .h(header)
            .opacity(header_opacity)
            .child(pane.header.clone().cached(full.clone()));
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
        let edge = (metrics.pane_gap > px(0.)).then(|| {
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
        let carried = drag(cx).read(cx).carried();
        let lifted = match carried.is_some_and(|carried| carried.is_pane(&state.block)) {
            true => LIFTED_OPACITY,
            false => 1.,
        };
        let place = div()
            .id(gpui::SharedString::from(frame.block.to_string()))
            .absolute()
            .left(bounds.left())
            .top(bounds.top())
            .w(bounds.size.width)
            .h(bounds.size.height)
            .rounded(metrics.pane_radius)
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
                    .child(header_view),
            )
            .children(edge)
            .children(self.highlight(&state.block, state.focused, window, cx));
        if frame.leaving {
            // Its buttons do nothing any more.
            let cover = div().absolute().inset_0().occlude();
            return Some(place.child(cover).into_any_element());
        }
        let place = place
            .on_hover(move |is_hovered, _, cx| {
                hovered.update(cx, |header, cx| header.set_pane_hovered(*is_hovered, cx))
            })
            .capture_any_mouse_down(self.pick_up(&state.session, &state.block))
            .on_mouse_down(MouseButton::Left, self.press(&frame.block, false, cx));
        let place = place.child(self.drop_target(&state.block, &pane.content, cx));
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
            });
            if only {
                cx.stop_propagation();
            }
        }
    }

    /// With Ctrl, the whole pane can be dragged, not only its header. What is under the pointer
    /// gets the press too: it can be a click on a link.
    fn pick_up(
        &self,
        session: &SessionId,
        block: &BlockId,
    ) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + use<> {
        let carried = Carried::Pane(session.clone(), block.clone());
        let workspace = self.workspace.clone();
        move |event: &MouseDownEvent, window: &mut Window, cx: &mut App| {
            if event.button != MouseButton::Left || event.modifiers != Modifiers::control() {
                return;
            }
            workspace.update(cx, |workspace, cx| {
                let load = workspace.load(carried.clone(), event.position, cx);
                drag(cx).update(cx, |drag, cx| drag.press(load, window, cx));
            });
        }
    }

    /// The terminal of a pane that is carried does not hold the mouse any more.
    fn follow_carried(&mut self, cx: &mut Context<Self>) {
        cx.notify();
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

    /// The line around the focused pane, when the user wants one.
    fn highlight(
        &self,
        block: &BlockId,
        focused: bool,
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
        Some(line(cx).inset_0().opacity(shown).into_any_element())
    }

    /// The same line, when it goes from pane to pane.
    fn moving_highlight(
        &self,
        frames: &[PaneFrame],
        tab: &TabPanes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let settings = Settings::get(cx);
        if !settings.pane_highlight || settings.pane_highlight_animation != HighlightAnimation::Move
        {
            return None;
        }
        let focused = |frame: &&PaneFrame| {
            let pane = tab.pane(&frame.block);
            pane.is_some_and(|pane| pane.content.read(cx).state().focused)
        };
        let bounds = frames.iter().find(focused)?.bounds;
        let policy = Motion::PaneSplit.transition(settings.animation);
        let bounds = transition("highlight", bounds, policy, window, cx);
        let line = line(cx)
            .left(bounds.left())
            .top(bounds.top())
            .w(bounds.size.width)
            .h(bounds.size.height);
        Some(line.into_any_element())
    }
}

fn settings_follow_mouse(cx: &App) -> bool {
    Settings::get(cx).focus_follows_mouse
}

fn line(cx: &App) -> gpui::Div {
    let color = Settings::get(cx).pane_highlight_color.color(Theme::get(cx));
    div()
        .absolute()
        .rounded(Metrics::get(cx).pane_radius)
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
        let animate = same_tab && self.drag.is_none();
        tab.place(&self.room, Metrics::get(cx).into(), animate);
        let style = Settings::get(cx).animation;
        let motion = tab.motion.as_mut().expect("just placed");
        let frames = motion.frames(style, window, cx);
        let moving = motion.is_moving();
        let handles_shown = !moving && motion.target().zoomed.is_none();
        let dividers = motion.target().places.dividers.clone();
        tab.drop_gone();

        let views: Vec<_> = frames
            .iter()
            .filter_map(|frame| self.frame(frame, &tab, window, cx))
            .collect();
        let highlight = self.moving_highlight(&frames, &tab, window, cx);
        let handles: Vec<_> = dividers
            .iter()
            .filter(|_| handles_shown)
            .map(|divider| self.handle(divider, cx))
            .collect();

        let moving = moving || self.room.area != self.room.content_area;
        if tab.is_moving() != moving {
            let id = tab.id.clone();
            let this = cx.entity();
            // The panes cannot be told in the middle of a drawing.
            window.defer(cx, move |window, cx| {
                this.update(cx, |this, cx| {
                    if let Some(tab) = this.tab(&id) {
                        tab.set_moving(moving, window, cx);
                    }
                })
            });
        }
        self.tabs.push(tab);
        let margin = Metrics::get(cx).pane_margin;
        area.children(views)
            .children(highlight)
            .children(handles)
            .children(self.follow_drag(cx))
            .children(self.drop_preview(window, cx))
            .child(zone(&cx.entity()).absolute().inset(-margin))
    }
}
