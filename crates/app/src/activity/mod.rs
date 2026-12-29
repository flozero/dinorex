//! Activity: the panes whose program says something, sorted by what matters most.
//!
//! It is a popup under its button when the tabs are above or below the panes. With a sidebar, it
//! takes the place of the tabs there. [`crate::core::Core::activity`] makes the list.

mod popup;
mod row;

pub use popup::{ActivityPopup, layer};
pub use row::{Look, heading, nothing, row};

use crate::core::{Badge, Group};
use crate::palette::{GoTo, Scope};
use crate::workspace::{Named, Workspace};
use dinorex_ui::{
    ActivityGrouping, Icon, IconButton, Settings, Tooltip, icon_button, update_settings,
};
use gpui::{App, Context, Div, Entity, MouseButton, Window, div, prelude::*};
use rex_client::{BlockId, SessionId};

/// Its button, in the bar and in the sidebar. Mark where it is drawn, in `Workspace::openers`.
pub fn button(workspace: &Entity<Workspace>, cx: &App) -> Div {
    let button = icon(workspace.read(cx), cx);
    let button = match Settings::get(cx).toolbar_placement.is_sidebar() {
        true => button.sidebar(),
        false => button,
    };
    let workspace = workspace.clone();
    div()
        .child(button)
        .on_mouse_down(MouseButton::Right, move |event, window, cx| {
            cx.stop_propagation();
            workspace.update(cx, |workspace, cx| {
                workspace.open_activity_menu(event.position, window, cx)
            });
        })
}

fn icon(workspace: &Workspace, cx: &App) -> IconButton {
    const TOGGLE: &str = "client.sidebar.activity.toggle";
    let is_open = workspace.shows_activity(cx);
    let icon = match is_open {
        true => Icon::ActivityFilled,
        false => Icon::Activity,
    };
    icon_button("activity", icon)
        .active(is_open)
        .disabled(!Settings::get(cx).tab_activity)
        .dot(!is_open && workspace.core().read(cx).wants_attention())
        .tooltip(Tooltip::new("Activity").shortcut(crate::actions::shortcut(TOGGLE, cx)))
        .on_click(|_, window, cx| crate::actions::dispatch(TOGGLE, window, cx))
}

impl Workspace {
    /// The popup is open, or the sidebar shows it.
    pub fn shows_activity(&self, cx: &App) -> bool {
        self.activity_popup().is_some() || self.is_activity_in_sidebar(cx)
    }

    pub fn is_activity_in_sidebar(&self, cx: &App) -> bool {
        let settings = Settings::get(cx);
        self.sidebar_activity && settings.tab_activity && settings.toolbar_placement.is_sidebar()
    }

    pub fn toggle_activity(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_hidden = self.is_folded() && Settings::get(cx).toolbar_placement.is_sidebar();
        match self.shows_activity(cx) && !is_hidden {
            true => self.hide_activity(window, cx),
            false => self.show_activity(window, cx),
        }
    }

    pub fn show_activity(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = Settings::get(cx);
        if settings.toolbar_placement.is_sidebar() {
            self.sidebar_activity = true;
            self.note_place(true, cx);
            return self.open_sidebar(cx);
        }
        if settings.one_switcher {
            return self.open_page(GoTo::new(Scope::Activity), window, cx);
        }
        self.open_activity_popup(window, cx);
    }

    fn hide_activity(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sidebar_activity = false;
        self.note_place(true, cx);
        self.close_activity_popup(window, cx);
        cx.notify();
    }

    /// The list as it is shown now. `filter` is in small letters.
    pub fn activity(&self, filter: &str, cx: &App) -> Vec<Group> {
        let settings = Settings::get(cx);
        let core = self.core().read(cx);
        core.activity(
            settings.activity_grouping,
            settings.idle_in_activity,
            filter,
        )
    }

    pub fn group_activity(&mut self, grouping: ActivityGrouping, cx: &mut Context<Self>) {
        update_settings(cx, |settings| settings.activity_grouping = grouping);
        cx.notify();
    }

    /// Goes to the next pane that waits for a look, or to the one before.
    pub fn step_waiting(&mut self, forward: bool, cx: &mut Context<Self>) {
        let here = self.current_pane(cx).map(|(_, pane)| pane);
        let next = self.core().read(cx).next_waiting(here.as_ref(), forward);
        if let Some((session, pane)) = next {
            self.go_to_pane(&session, &pane, cx);
        }
    }

    /// Takes the results out of the list. What works or waits for the user stays.
    pub fn clear_activity(&mut self, cx: &mut Context<Self>) {
        let core = self.core().clone();
        core.update(cx, |core, cx| {
            let groups = core.activity(ActivityGrouping::Session, false, "");
            let panes = groups.into_iter().flat_map(|group| group.entries);
            let panes: Vec<BlockId> = panes.map(|entry| entry.pane).collect();
            core.mark(cx, |marks| {
                for pane in &panes {
                    marks.clear(pane);
                }
            });
        });
    }

    /// The panes that Mark as Unread is about: the pane itself, or all the ones of a tab.
    pub fn panes_to_mark(&self, cx: &App) -> Vec<BlockId> {
        if let Some(Named::Tab(session, tab)) = self.target() {
            let session = self.find(session, cx);
            let Some(tab) = session.as_ref().and_then(|session| session.window(tab)) else {
                return Vec::new();
            };
            let mut panes: Vec<_> = tab.blocks().map(|block| block.id.clone()).collect();
            // The mark is for the first one: the user sees it when they come back.
            panes.sort_by_key(|pane| !tab.is_visible(pane));
            return panes;
        }
        let pane = self.current_pane(cx);
        pane.into_iter().map(|(_, pane)| pane).collect()
    }

    /// Whether there is something to mark as read.
    pub fn has_unread(&self, panes: &[BlockId], cx: &App) -> bool {
        let core = self.core().read(cx);
        let badges = panes.iter().filter_map(|pane| core.badge(pane));
        // A question stays until it has its answer.
        badges.into_iter().any(|badge| badge != Badge::Blocked)
    }

    pub fn mark_unread(&mut self, panes: &[BlockId], unread: bool, cx: &mut Context<Self>) {
        self.core().clone().update(cx, |core, cx| {
            core.mark(cx, |marks| match unread {
                // One pane is enough to find the tab again.
                true => panes.iter().take(1).for_each(|pane| marks.set_unread(pane)),
                false => panes.iter().for_each(|pane| marks.read(pane)),
            })
        });
    }

    /// Whether this pane is still in its session.
    pub fn has_pane(&self, session: &SessionId, pane: &BlockId, cx: &App) -> bool {
        let session = self.find(session, cx);
        session.is_some_and(|session| session.window_of(pane).is_some())
    }
}
