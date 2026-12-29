//! The bar with the session button, the tabs of the session, and the buttons on the right.

mod layout;
mod mouse;
mod session_button;
mod tab_view;
mod tabs;

use crate::activity;
use crate::core::Tab;
use crate::drag::{drag, zone};
use crate::hosts::{self, HERE};
use crate::reorder::Reorder;
use crate::tab_parts::hideable;
use crate::window_mover::moves_window;
use crate::workspace::Workspace;
use dinorex_ui::{BarButton, Icon, IconButton, Metrics, Settings, Tooltip, icon_button};
use gpui::{
    AnyElement, App, Context, Div, Entity, Pixels, SharedString, Window, div, prelude::*, px,
};
use layout::{INSET, SPACE, TabsLayout};
use rex_client::{Session, SessionId, WindowId};
use session_button::Label;
use std::collections::HashSet;

pub struct TabBar {
    workspace: Entity<Workspace>,
    hovered: Option<SharedString>,
    drag: Option<Reorder<SharedString>>,
    /// The width of the tabs while the mouse closes them.
    frozen: Option<Pixels>,
    scroll: Pixels,
    /// From the start of the bar to the first tab.
    tabs_x: Pixels,
    /// The tab that was last scrolled into view, and the space there was.
    revealed: Option<(SharedString, Pixels)>,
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
        cx.observe(&drag(cx), |_, _, cx| cx.notify()).detach();
        Self {
            workspace,
            hovered: None,
            drag: None,
            frozen: None,
            scroll: px(0.),
            tabs_x: px(0.),
            revealed: None,
            shown: Shown::default(),
        }
    }

    fn workspace(&self) -> &Entity<Workspace> {
        &self.workspace
    }

    /// Compares what is on screen with what comes, before drawing it.
    fn update_shown(
        &mut self,
        session: Option<&Session>,
        active: Option<&WindowId>,
        tabs: Vec<Tab>,
        layout: TabsLayout,
    ) {
        let id = session.map(|session| session.id.clone());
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

        let revealed = selected.map(|index| (shown.tabs[index].key.clone(), layout.available));
        if let Some(index) = selected
            && revealed != self.revealed
        {
            self.scroll = layout.reveal(index, self.scroll);
            self.revealed = revealed;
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
        let workspace = self.workspace.read(cx);
        let core = workspace.core().read(cx);
        let host = (*core.host() != HERE).then(|| hosts::name_of(core.host(), cx));
        let is_alone = core.state().sessions.len() == 1 && !hosts::has_remote(cx);
        let name: Option<SharedString> = match &session {
            // It is the only one that the button can be about.
            Some(_) if is_alone => None,
            Some(session) => Some(session.label.clone().into()),
            None => Some("Sessions".into()),
        };
        let label = name.map(|session| Label { session, host });
        let tabs: Vec<Tab> = session
            .iter()
            .flat_map(|session| &session.windows)
            .map(|tab| core.tab(tab))
            .collect();

        let button = session_button::width(label.as_ref(), window);
        self.tabs_x = metrics.bar_inset + button + SPACE + INSET;
        let room = layout::room_for_tabs(width, button, button_count(cx), &metrics);
        let fill = Settings::get(cx).tabs_fill_space;
        let layout = TabsLayout::new(room, tabs.len(), fill, self.frozen);
        let active = self.workspace.read(cx).tab_id().cloned();
        self.update_shown(session.as_deref(), active.as_ref(), tabs, layout);

        let workspace = self.workspace.clone();
        let connected = workspace.read(cx).is_connected(cx);
        let tabs = self.tabs(width, window, cx);
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .w(width)
            .h(metrics.bar_height)
            .px(metrics.bar_inset)
            .child(session_button::session_button(
                &workspace, label, button, window, cx,
            ))
            .child(
                div()
                    .ml(SPACE)
                    .w(room)
                    .h(metrics.tab_track_height)
                    .children(tabs),
            )
            .child(div().ml(SPACE).child(buttons(&workspace, connected, cx)))
            .child(zone(&cx.entity()).absolute().inset_0())
            .into_any_element()
    }
}

fn button_count(cx: &App) -> f32 {
    let settings = Settings::get(cx);
    let shown = BarButton::ALL.iter();
    let shown = shown.filter(|button| settings.shows_bar_button(**button));
    let navigate = if settings.back_forward_buttons { 2 } else { 0 };
    (shown.count() + navigate) as f32
}

fn buttons(workspace: &Entity<Workspace>, connected: bool, cx: &App) -> Div {
    div()
        .flex()
        .flex_none()
        .children(navigate_buttons(workspace, cx))
        .children(
            hideable(
                BarButton::Activity,
                activity::button(workspace, cx),
                workspace,
                cx,
            )
            .map(|button| button.child(workspace.read(cx).openers.activity.mark())),
        )
        .children(
            hideable(BarButton::Palette, palette_button(cx), workspace, cx)
                .map(|button| button.child(workspace.read(cx).openers.commands.mark())),
        )
        .children(hideable(
            BarButton::NewTab,
            icon_button("new-tab", Icon::Plus)
                .disabled(!connected)
                .tooltip(
                    Tooltip::new("New Tab")
                        .shortcut(crate::actions::shortcut("client.tab.new", cx)),
                )
                .on_click(|_, window, cx| crate::actions::dispatch("client.tab.new", window, cx)),
            workspace,
            cx,
        ))
}

/// Back and Forward, when the user wants them. They are in the sidebar too.
pub fn navigate_buttons(workspace: &Entity<Workspace>, cx: &App) -> Vec<IconButton> {
    if !Settings::get(cx).back_forward_buttons {
        return Vec::new();
    }
    let button = |id: &'static str, icon, label, forward| {
        let tooltip = Tooltip::new(label).shortcut(crate::actions::shortcut(id, cx));
        icon_button(id, icon)
            .disabled(workspace.read(cx).next_place(forward, cx).is_none())
            .tooltip(tooltip)
            .on_click(move |_, window, cx| crate::actions::dispatch(id, window, cx))
    };
    vec![
        button("client.navigate.back", Icon::ChevronLeft, "Back", false),
        button(
            "client.navigate.forward",
            Icon::ChevronRight,
            "Forward",
            true,
        ),
    ]
}

/// The same one is in the sidebar. Mark where it is drawn, in `Workspace::openers`.
pub fn palette_button(cx: &App) -> IconButton {
    let tooltip = Tooltip::new("Command Palette");
    icon_button("palette", Icon::Command)
        .tooltip(tooltip.shortcut(crate::actions::shortcut("client.palette.toggle", cx)))
        .on_click(|_, window, cx| crate::actions::dispatch("client.palette.toggle", window, cx))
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
