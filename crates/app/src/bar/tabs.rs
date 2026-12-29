//! The row of tabs, with everything that moves in it.

use super::TabBar;
use super::layout::{GAP, INSET, TabsLayout};
use super::tab_view::{TabView, leaving_tab};
use crate::core::Tab;
use crate::drag::{self, LIFTED_OPACITY, LINE, Target, drop_area, drop_line};
use crate::tab_parts::part;
use dinorex_ui::{Metrics, Motion, Settings, Theme, fading_edges, scaled};
use gpui::{AnyElement, App, Context, Div, Edges, Pixels, Window, div, prelude::*, px};
use gpui_base::motion::{Presence, Transition, transition};
use rex_client::WindowId;
use std::time::Duration;

/// How far a new tab slides, and how far the tabs of another session come from.
const NEW_TAB_SLIDE: Pixels = px(24.);
const SESSION_DROP: Pixels = px(12.);

impl TabBar {
    pub(super) fn tabs(
        &mut self,
        bar: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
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
            .children(self.tab_views(layout, bar, window, cx))
            .children(self.drop_mark(layout, window, cx));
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

        let carried = drag::drag(cx).read(cx).carried().cloned();
        let is_lifted = |id: &WindowId| carried.as_ref().is_some_and(|carried| carried.has_tab(id));
        let is_faded =
            |id: &WindowId, cx: &App| is_lifted(id) || self.workspace.read(cx).is_elsewhere(id, cx);

        let shortcuts = self.workspace.read(cx).tab_keys(cx);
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
                shortcut: shortcuts.get(&tab.id).cloned(),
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
                .when(is_faded(&tab.id, cx), |view| view.opacity(LIFTED_OPACITY))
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

    /// Where a release would put what the mouse carries.
    fn drop_mark(&self, layout: TabsLayout, window: &Window, cx: &App) -> Option<Div> {
        /// Shorter than a tab, as the lines between them.
        const LENGTH: Pixels = px(20.);
        let metrics = Metrics::get(cx);
        let window = window.window_handle().window_id();
        let tabs = &self.shown.tabs;
        let place = |id: &WindowId| tabs.iter().position(|tab| tab.id == *id);
        let x = |index: usize| layout.start(index) - self.scroll;
        match drag::drag(cx).read(cx).target_in(window)? {
            Target::Tab(_, tab) => Some(
                drop_area(cx)
                    .top((metrics.tab_track_height - metrics.tab_height) / 2.)
                    .left(x(place(tab)?))
                    .w(layout.tab)
                    .h(metrics.tab_height)
                    .rounded(metrics.tab_height / 2.),
            ),
            Target::Gap(session, before) if self.shown.session.as_ref() == Some(session) => {
                let gap = before.as_ref().and_then(place).unwrap_or(tabs.len());
                let last = layout.track - INSET * 2. - LINE;
                let middle = x(gap) - (GAP + LINE) / 2.;
                Some(
                    drop_line(cx)
                        .top((metrics.tab_track_height - LENGTH) / 2.)
                        .left(middle.min(last).max(px(0.)))
                        .w(LINE)
                        .h(LENGTH),
                )
            }
            _ => None,
        }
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
}
