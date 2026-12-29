//! The activity in the sidebar, in place of the tabs.

use super::Sidebar;
use crate::activity::{Look, heading, nothing, row};
use crate::core::Entry;
use crate::tab_parts::close_button;
use crate::workspace::Named;
use dinorex_ui::{Metrics, Theme};
use gpui::{
    AnyElement, App, Context, Div, ElementId, MouseButton, Pixels, SharedString, div, prelude::*,
    px,
};

const CLOSE: Pixels = px(20.);

impl Sidebar {
    pub(super) fn activity(&self, cx: &mut Context<Self>) -> Div {
        let workspace = self.workspace.read(cx);
        let filter = workspace.filter_text(cx);
        let groups = workspace.activity(&filter, cx);
        let current = workspace.current_pane(cx).map(|(_, pane)| pane);
        let metrics = Metrics::get(cx);
        let mut rows = Vec::new();
        for (index, group) in groups.iter().enumerate() {
            rows.push(heading(group, index == 0, cx).into_any_element());
            for entry in &group.entries {
                let is_current = Some(&entry.pane) == current.as_ref();
                rows.push(self.activity_row(entry, is_current, cx));
            }
        }
        let empty = rows.is_empty().then(|| nothing(!filter.is_empty(), cx));
        div()
            .flex()
            .flex_col()
            .gap(metrics.sidebar_row_gap)
            .px(metrics.sidebar_inset)
            .pb(px(4.))
            .children(rows)
            .children(empty)
    }

    fn activity_row(&self, entry: &Entry, is_current: bool, cx: &mut Context<Self>) -> AnyElement {
        let key: SharedString = entry.pane.to_string().into();
        let is_hovered = self.hovered.as_ref() == Some(&key);
        let look = match (is_current, is_hovered) {
            (true, _) => Look::Current,
            (false, true) => Look::Hovered,
            (false, false) => Look::Plain,
        };
        let about = about(entry, &self.workspace, cx);
        let (session, tab) = (entry.session.clone(), entry.tab.clone());
        let (go, middle) = (entry.clone(), about.clone());
        let close = is_hovered.then(|| self.close_activity(&about, &key, cx));
        row(entry, look, cx)
            .children(close)
            .on_hover(self.follow_hover(&key, cx))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let (session, tab) = (session.clone(), tab.clone());
                    this.workspace
                        .update(cx, |workspace, cx| match event.modifiers.control {
                            true => workspace.tab_to_new_window(session, tab, cx),
                            false => workspace.go_to_pane(&go.session, &go.pane, cx),
                        });
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, window, cx| this.close(&middle, window, cx)),
            )
            .on_mouse_down(MouseButton::Right, self.open_menu(about))
            .into_any_element()
    }

    /// The cross, on the line of the title.
    fn close_activity(
        &self,
        about: &Named,
        key: &SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let color = Theme::get(cx).surfaces.text;
        let id = ElementId::from((ElementId::from(key.clone()), "close"));
        let about = about.clone();
        let asked = self.workspace.read(cx).asked_about(&about);
        div()
            .absolute()
            .top(px(4.))
            .right(px(7.))
            .size(CLOSE)
            .child(
                close_button(&self.workspace, id, CLOSE, color, cx)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.close(&about, window, cx)),
                    ),
            )
            .children(asked.map(|target| target.mark()))
    }
}

/// A pane that is alone in its tab stands for the tab.
fn about(entry: &Entry, workspace: &gpui::Entity<crate::workspace::Workspace>, cx: &App) -> Named {
    let session = workspace.read(cx).find(&entry.session, cx);
    let tab = session
        .as_ref()
        .and_then(|session| session.window(&entry.tab));
    match tab.is_some_and(|tab| tab.blocks().count() == 1) {
        true => Named::Tab(entry.session.clone(), entry.tab.clone()),
        false => Named::Pane(entry.session.clone(), entry.pane.clone()),
    }
}
