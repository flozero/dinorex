//! The sidebar: every session with its tabs.

mod drops;
mod footer;
mod list;
mod mouse;
mod row_view;
mod rows;

use crate::actions::{dispatch, shortcut};
use crate::bar::{navigate_buttons, palette_button};
use crate::drag::{drag, zone};
use crate::reorder::Reorder;
use crate::reveal::{calls_toolbar, toolbar_share};
use crate::window_mover::moves_window;
use crate::workspace::{Named, Workspace};
use dinorex_ui::{Icon, IconButton, Metrics, Motion, Settings, Tooltip, fading_edges, icon_button};
use gpui::{
    Context, Edges, Entity, Pixels, ScrollHandle, SharedString, Window, div, prelude::*, px,
};
use gpui_base::motion::spring;
use mouse::Dragged;

pub struct Sidebar {
    workspace: Entity<Workspace>,
    hovered: Option<SharedString>,
    drag: Option<(Dragged, Reorder<Named>)>,
    /// The width when the edge was pressed, and where the pointer was.
    resize: Option<(Pixels, Pixels)>,
    scroll: ScrollHandle,
    /// The tab that was last scrolled into view, and the height of the list then.
    revealed: Option<(SharedString, Pixels)>,
}

/// How much of the list fades out at its top and at its bottom.
const FADE: Pixels = px(18.);

impl Sidebar {
    pub fn new(workspace: Entity<Workspace>, cx: &mut Context<Self>) -> Self {
        cx.observe(&workspace, |_, _, cx| cx.notify()).detach();
        cx.observe(&drag(cx), |_, _, cx| cx.notify()).detach();
        Self {
            workspace,
            hovered: None,
            drag: None,
            resize: None,
            scroll: ScrollHandle::new(),
            revealed: None,
        }
    }

    fn header(&self, connected: bool, cx: &gpui::App) -> impl IntoElement + use<> {
        let run = |id: &'static str| {
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut gpui::App| {
                dispatch(id, window, cx)
            }
        };
        let navigate = navigate_buttons(&self.workspace, cx).into_iter();
        div()
            .flex()
            .size_full()
            .justify_between()
            .child(
                icon_button("fold", Icon::Sidebar)
                    .sidebar()
                    .tooltip(
                        Tooltip::new("Toggle Sidebar")
                            .shortcut(shortcut("client.sidebar.toggle", cx)),
                    )
                    .on_click(run("client.sidebar.toggle")),
            )
            .child(
                div()
                    .flex()
                    .gap(px(2.))
                    .children(navigate.map(IconButton::sidebar))
                    .child(
                        icon_button("activity", Icon::Activity)
                            .sidebar()
                            .disabled(true)
                            .tooltip(Tooltip::new("Activity")),
                    )
                    .child(
                        div()
                            .relative()
                            .child(palette_button(cx).sidebar())
                            .child(self.workspace.read(cx).openers.commands.mark()),
                    )
                    .child(
                        icon_button("new-tab", Icon::Plus)
                            .sidebar()
                            .disabled(!connected)
                            .tooltip(
                                Tooltip::new("New Tab").shortcut(shortcut("client.tab.new", cx)),
                            )
                            .on_click(run("client.tab.new")),
                    ),
            )
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let metrics = Metrics::get(cx);
        let width = Settings::get(cx).sidebar_width;
        let workspace = self.workspace.clone();
        let connected = workspace.read(cx).is_connected(cx);
        let (rows, height) = self.list(width, window, cx);
        // Scrolled to its end, the list follows its height: it slides down with the rows.
        let policy = Motion::sidebar_rows(Settings::get(cx).animation);
        let height = height.max(spring("list-height", height, policy, window, cx));

        // The fades grow with what is hidden above and below.
        let hidden_above = -self.scroll.offset().y;
        let hidden_below = self.scroll.max_offset().y - hidden_above;
        let fade = Edges {
            top: hidden_above.clamp(px(0.), FADE),
            bottom: hidden_below.clamp(px(0.), FADE),
            ..Default::default()
        };
        let list = div()
            .id("sidebar-list")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(
                // A margin would not count in how far the list scrolls.
                div()
                    .pt(metrics.sidebar_list_top - metrics.sidebar_header)
                    .child(div().relative().h(height + px(4.)).children(rows)),
            );
        let share = toolbar_share(&workspace, window, cx);
        let buttons_y = (metrics.sidebar_header + px(8.) - metrics.sidebar_button) / 2.;
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .child(
                calls_toolbar(moves_window("sidebar-header", window, cx), &workspace, cx)
                    .flex_none()
                    .h(metrics.sidebar_header)
                    .pt(buttons_y)
                    .px(metrics.sidebar_inset)
                    .children((share > 0.).then(|| {
                        let header = div().size_full().opacity(share);
                        header.child(self.header(connected, cx))
                    })),
            )
            .child(div().flex_1().min_h_0().child(fading_edges(list, fade)))
            .child(footer::footer(&workspace, width, window, cx))
            .child(self.edge(width, cx))
            .child(self.follow_mouse(cx))
            .child(zone(&cx.entity()).absolute().inset_0())
    }
}
