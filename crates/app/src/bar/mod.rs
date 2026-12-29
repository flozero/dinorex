//! The bar with the session button, the tabs of the session, and the buttons on the right.

mod layout;
mod session_button;
mod tab_view;

use crate::core::Tab;
use crate::reorder::Reorder;
use crate::tab_parts::part;
use crate::window_mover::moves_window;
use crate::workspace::{Named, Workspace};
use dinorex_ui::{
    Icon, Metrics, Motion, Settings, Theme, Tooltip, fading_edges, icon_button, scaled,
};
use gpui::{
    AnyElement, App, Context, Div, Edges, Entity, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, ScrollEvent, SharedString, Window, canvas, div, prelude::*, px,
};
use gpui_base::motion::{Presence, Transition, transition};
use layout::{GAP, INSET, SPACE, TabsLayout};
use rex_client::{Session, SessionId};
use std::collections::HashSet;
use std::time::Duration;
use tab_view::{TabView, leaving_tab};

/// How far a new tab slides, and how far the tabs of another session come from.
const NEW_TAB_SLIDE: Pixels = px(24.);
const SESSION_DROP: Pixels = px(12.);

pub struct TabBar {
    workspace: Entity<Workspace>,
    hovered: Option<SharedString>,
    drag: Option<Reorder<SharedString>>,
    /// The width of the tabs while the mouse closes them.
    frozen: Option<Pixels>,
    scroll: Pixels,
    /// The tab that was last scrolled into view.
    revealed: Option<SharedString>,
    shown: Shown,
}

/// What the bar showed last, to know what is new.
#[derive(Default)]
struct Shown {
    session: Option<SessionId>,
    tabs: Vec<Tab>,
    selected: Option<usize>,
    layout: Option<TabsLayout>,
    /// The tabs that slide in: the ones opened while their session was on screen.
    entering: HashSet<SharedString>,
    leaving: Option<Leaving>,
    /// Counts the changes of session, to tell their animations apart.
    changes: usize,
}

struct Leaving {
    tabs: Vec<Tab>,
    selected: Option<usize>,
    layout: TabsLayout,
}

impl TabBar {
    pub fn new(workspace: Entity<Workspace>, cx: &mut Context<Self>) -> Self {
        cx.observe(&workspace, |_, _, cx| cx.notify()).detach();
        Self {
            workspace,
            hovered: None,
            drag: None,
            frozen: None,
            scroll: px(0.),
            revealed: None,
            shown: Shown::default(),
        }
    }

    fn workspace(&self) -> &Entity<Workspace> {
        &self.workspace
    }

    fn hover(&mut self, key: &SharedString, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
            self.hovered = Some(key.clone());
        } else if self.hovered.as_ref() == Some(key) {
            self.hovered = None;
        }
        cx.notify();
    }

    fn press(
        &mut self,
        index: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(session), Some(tab)) = (self.shown.session.clone(), self.shown.tabs.get(index))
        else {
            return;
        };
        let (id, key) = (tab.id.clone(), tab.key.clone());
        let several = event.modifiers.control || event.modifiers.shift;
        self.workspace
            .update(cx, |workspace, cx| match event.click_count {
                2 if !several => workspace.start_rename(Named::Tab(session, id), window, cx),
                _ => workspace.click_tab(&session, &id, event.modifiers, cx),
            });
        if !several && event.click_count == 1 {
            self.drag = Some(Reorder::press(key, index, event.position.x));
        }
    }

    fn drag_to(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let (Some(drag), Some(layout)) = (&mut self.drag, self.shown.layout) else {
            return;
        };
        if !event.dragging() || drag.from >= layout.count {
            self.drag = None;
        } else {
            drag.follow(event.position.x, &vec![layout.tab; layout.count], GAP);
        }
        cx.notify();
    }

    fn drop_tab(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        cx.notify();
        let tab = self.shown.tabs.iter().find(|tab| tab.key == drag.key);
        if let (Some(session), Some(tab)) = (self.shown.session.clone(), tab)
            && drag.to != drag.from
        {
            let id = tab.id.clone();
            self.workspace.update(cx, |workspace, cx| {
                workspace.move_tab(&session, &id, drag.to, cx)
            });
        }
    }

    /// The tabs keep their width, so that the next cross comes under the pointer.
    fn close_with_mouse(&mut self, index: usize, cx: &mut Context<Self>) {
        let (Some(session), Some(tab)) = (self.shown.session.clone(), self.shown.tabs.get(index))
        else {
            return;
        };
        let is_last = index + 1 == self.shown.tabs.len();
        self.frozen = match is_last {
            true => None,
            false => self.shown.layout.map(|layout| layout.tab),
        };
        let id = tab.id.clone();
        self.workspace.update(cx, |workspace, cx| {
            workspace.close_tabs(&session, &[id], cx)
        });
    }

    fn scroll_by(&mut self, event: &ScrollEvent, window: &Window, cx: &mut Context<Self>) {
        let Some(layout) = self.shown.layout else {
            return;
        };
        let delta = event.delta.pixel_delta(window.line_height());
        let delta = if delta.x.abs() > delta.y.abs() {
            delta.x
        } else {
            delta.y
        };
        self.scroll = layout.clamp_scroll(self.scroll - delta);
        cx.notify();
    }

    /// Compares what is on screen with what comes, before drawing it.
    fn update_shown(&mut self, session: Option<&Session>, tabs: Vec<Tab>, layout: TabsLayout) {
        let id = session.map(|session| session.id.clone());
        let active = session.and_then(|session| session.active_window.as_ref());
        let selected = tabs.iter().position(|tab| Some(&tab.id) == active);
        let shown = &mut self.shown;
        if shown.session == id {
            let is_new = |tab: &&Tab| shown.tabs.iter().all(|old| old.key != tab.key);
            let new: Vec<_> = tabs
                .iter()
                .filter(is_new)
                .map(|tab| tab.key.clone())
                .collect();
            // The first tab of a session is not new: the session is.
            if !shown.tabs.is_empty() {
                shown.entering.extend(new);
            }
        } else {
            let old = std::mem::take(&mut shown.tabs);
            shown.leaving = shown
                .layout
                .filter(|_| !old.is_empty())
                .map(|layout| Leaving {
                    tabs: old,
                    selected: shown.selected,
                    layout,
                });
            shown.changes += 1;
            shown.entering.clear();
            shown.session = id;
            self.frozen = None;
            self.drag = None;
            self.scroll = px(0.);
        }
        shown.tabs = tabs;
        shown.selected = selected;
        shown.layout = Some(layout);

        let key = selected.map(|index| shown.tabs[index].key.clone());
        if let Some(index) = selected
            && key != self.revealed
        {
            self.scroll = layout.reveal(index, self.scroll);
            self.revealed = key;
        }
        self.scroll = layout.clamp_scroll(self.scroll);
    }

    /// The bar for a window of this width.
    pub fn draw(
        &mut self,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let metrics = Metrics::get(cx);
        let session = self.workspace.read(cx).session(cx);
        let name: SharedString = match &session {
            Some(session) => session.label.clone().into(),
            None => "Sessions".into(),
        };
        let core = self.workspace.read(cx).core().read(cx);
        let tabs: Vec<Tab> = session
            .iter()
            .flat_map(|session| &session.windows)
            .map(|tab| core.tab(tab))
            .collect();

        let button = session_button::width(&name, window);
        let room = layout::room_for_tabs(width, button, &metrics);
        let fill = Settings::get(cx).tabs_fill_space;
        let layout = TabsLayout::new(room, tabs.len(), fill, self.frozen);
        self.update_shown(session.as_deref(), tabs, layout);

        let workspace = self.workspace.clone();
        let connected = workspace.read(cx).is_connected(cx);
        let tabs = self.tabs(width, window, cx);
        div()
            .flex()
            .flex_none()
            .items_center()
            .w(width)
            .h(metrics.bar_height)
            .px(metrics.bar_inset)
            .child(session_button::session_button(
                &workspace, name, button, window, cx,
            ))
            .child(
                div()
                    .ml(SPACE)
                    .w(room)
                    .h(metrics.tab_track_height)
                    .children(tabs),
            )
            .child(div().ml(SPACE).child(buttons(connected)))
            .into_any_element()
    }

    fn tabs(&mut self, bar: Pixels, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let layout = self.shown.layout.filter(|layout| layout.count > 0)?;
        let metrics = Metrics::get(cx);
        let style = Settings::get(cx).animation;
        let changes = self.shown.changes;

        // A new width of the window moves the tabs at once, so it is a part of the ids.
        let width_id = format!("track-{changes}-{bar}");
        let policy = Motion::TabGeometry.transition(style);
        let track = transition(width_id, layout.track, policy, window, cx);
        let (fade_left, fade_right) = layout.fades(self.scroll);
        let fade = Edges {
            left: fade_left,
            right: fade_right,
            ..Default::default()
        };

        let leaving = self.leaving_tabs(changes, window, cx);
        let arrive = if changes > 1 {
            let policy = Motion::TabsIn
                .transition(style)
                .delay(match leaving.is_some() {
                    true => Duration::from_millis(120),
                    false => Duration::ZERO,
                });
            Presence::new(format!("tabs-in-{changes}"), true)
                .transition(policy)
                .sample(window, cx)
                .progress
        } else {
            1.
        };

        let surfaces = &Theme::get(cx).surfaces;
        let track_color = surfaces.tab_track;
        let row = div()
            .relative()
            .size_full()
            .top(SESSION_DROP * (arrive - 1.))
            .children(self.tab_views(layout, bar, window, cx));
        let content = div().size_full().px(INSET).child(
            div()
                .id("tabs-scroll")
                .size_full()
                .on_scroll(cx.listener(|this, event, window, cx| this.scroll_by(event, window, cx)))
                .child(fading_edges(
                    div()
                        .size_full()
                        .overflow_hidden()
                        .child(scaled(row, 1., arrive)),
                    fade,
                )),
        );
        let track = div()
            .id("tabs-track")
            .relative()
            .w(track)
            .h_full()
            .rounded(metrics.tab_track_height / 2.)
            // One tab alone has no track around it.
            .when(layout.count > 1, |row| row.bg(track_color))
            .children(leaving)
            .child(content)
            .child(self.follow_mouse(cx))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !hovered && this.frozen.take().is_some() {
                    cx.notify();
                }
            }));
        Some(div().size_full().child(track))
    }

    fn tab_views(
        &mut self,
        layout: TabsLayout,
        bar: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let style = Settings::get(cx).animation;
        let metrics = Metrics::get(cx);
        let entity = cx.entity();
        let sizes = vec![layout.tab; layout.count];
        let drag = self.drag.clone().filter(|drag| {
            let tab = self.shown.tabs.get(drag.from);
            drag.started && tab.is_some_and(|tab| tab.key == drag.key)
        });
        let order = match &drag {
            Some(drag) => drag.order(layout.count),
            None => (0..layout.count).collect(),
        };
        let top = (metrics.tab_track_height - metrics.tab_height) / 2.;
        let is_loud = |index: usize, bar: &Self| {
            bar.shown.selected == Some(index)
                || bar.hovered.as_ref() == Some(&bar.shown.tabs[index].key)
        };

        let mut views = Vec::with_capacity(layout.count);
        let mut on_top = None;
        for (place, &index) in order.iter().enumerate() {
            let tab = self.shown.tabs[index].clone();
            let dragged = drag.as_ref().filter(|drag| drag.from == index);
            let id = |name: &str| format!("{}-{name}-{bar}", tab.key);
            // Under the pointer a tab follows at once. The others glide.
            let (x, policy) = match dragged {
                Some(drag) => (drag.position(&sizes, GAP), Transition::new(Duration::ZERO)),
                None => (layout.start(place), Motion::TabGeometry.transition(style)),
            };
            let x = transition(id("x"), x, policy, window, cx);
            let policy = Motion::TabGeometry.transition(style);
            let width = transition(id("width"), layout.tab, policy.clone(), window, cx);
            let entered = match self.shown.entering.contains(&tab.key) {
                true => {
                    let presence = Presence::new(part(&tab.key, "enter"), true).transition(policy);
                    presence.sample(window, cx).progress
                }
                false => 1.,
            };
            let previous = place.checked_sub(1).map(|place| order[place]);
            let workspace = self.workspace.clone();
            let Some(session) = self.shown.session.clone() else {
                continue;
            };
            let view = TabView {
                session: &session,
                index,
                width,
                selected: self.shown.selected == Some(index),
                picked: workspace.read(cx).is_picked(&tab.id),
                hovered: drag.is_none() && self.hovered.as_ref() == Some(&tab.key),
                dragged: dragged.is_some(),
                divider: drag.is_none()
                    && previous.is_some_and(|other| !is_loud(other, self) && !is_loud(index, self)),
                tab: &tab,
            };
            let slide = NEW_TAB_SLIDE * (1. - entered);
            let view = view.render(&entity, &workspace, window, cx);
            let view = div()
                .absolute()
                .top(top)
                .left(x - self.scroll + slide)
                .w(width)
                .h(metrics.tab_height)
                .child(scaled(view, 1., entered.clamp(0., 1.)))
                .into_any_element();
            match dragged {
                Some(_) => on_top = Some(view),
                None => views.push(view),
            }
        }
        views.extend(on_top);
        views
    }

    /// The tabs of the session shown before, while they fade out.
    fn leaving_tabs(&mut self, change: usize, window: &mut Window, cx: &mut App) -> Option<Div> {
        let leaving = self.shown.leaving.as_ref()?;
        let policy = Motion::TabsOut.transition(Settings::get(cx).animation);
        let gone = Presence::new(format!("tabs-out-{change}"), true)
            .transition(policy)
            .sample(window, cx);
        if gone.progress >= 1. {
            self.shown.leaving = None;
            return None;
        }
        let metrics = Metrics::get(cx);
        let tab = |(index, tab): (usize, &Tab)| {
            div()
                .absolute()
                .left(INSET + leaving.layout.start(index))
                .w(leaving.layout.tab)
                .h(metrics.tab_height)
                .child(leaving_tab(
                    tab,
                    leaving.selected == Some(index),
                    gone.progress,
                    cx,
                ))
        };
        let tabs = leaving.tabs.iter().enumerate().map(tab);
        let row = div()
            .absolute()
            .top(px(2.) + SESSION_DROP * gone.progress)
            .left(px(0.))
            .w(leaving.layout.track)
            .h(metrics.tab_height)
            .children(tabs);
        Some(row)
    }

    /// The drag goes on when the pointer leaves the bar.
    fn follow_mouse(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let bar = cx.entity();
        let dragging = self.drag.is_some();
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                if !dragging {
                    return;
                }
                let up = bar.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.bubble() {
                        bar.update(cx, |bar, cx| bar.drag_to(event, cx));
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.bubble() {
                        up.update(cx, |bar, cx| bar.drop_tab(cx));
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }
}

/// The activity and the palette come with later parts.
fn buttons(connected: bool) -> Div {
    div()
        .flex()
        .flex_none()
        .child(
            icon_button("activity", Icon::Activity)
                .disabled(true)
                .tooltip(Tooltip::new("Activity")),
        )
        .child(
            icon_button("palette", Icon::Command)
                .disabled(true)
                .tooltip(Tooltip::new("Command Palette")),
        )
        .child(
            icon_button("new-tab", Icon::Plus)
                .disabled(!connected)
                .tooltip(Tooltip::new("New Tab").shortcut(crate::actions::shortcut("tab.new")))
                .on_click(|_, window, cx| {
                    window.dispatch_action(Box::new(crate::actions::Run("tab.new")), cx)
                }),
        )
}

impl Render for TabBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = crate::window_frame::content_size(window).width;
        let bar = self.draw(width, window, cx);
        /// The bar while another window is active.
        const INACTIVE_OPACITY: f32 = 0.5;
        moves_window("bar", window, cx)
            .when(!window.is_window_active(), |view| {
                view.opacity(INACTIVE_OPACITY)
            })
            .child(bar)
    }
}
