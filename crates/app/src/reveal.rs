//! The toolbar and the pane headers when the user hides them: they come over the panes while the
//! pointer is where they were, or for a moment after an action.

use crate::workspace::Workspace;
use dinorex_ui::settings::ShownWhen;
use dinorex_ui::{Elevation, Metrics, Motion, Settings, Theme, ToolbarPlacement, hairline};
use gpui::{
    AnyElement, App, Context, Div, Entity, IntoElement, ParentElement, Pixels, Stateful, Styled,
    Task, Window, div, prelude::*, px,
};
use gpui_base::motion::transition;
use std::time::Duration;

/// How long the actions show them.
const A_MOMENT: Duration = Duration::from_secs(3);

/// The part of the edge of the window that calls the bar.
const EDGE: Pixels = px(8.);

/// Why something hidden is on screen.
#[derive(Default)]
pub struct Reveal {
    is_hovered: bool,
    /// The pointer has left for a menu that was opened from there.
    is_held: bool,
    /// Runs until the moment is over.
    moment: Option<Task<()>>,
}

impl Reveal {
    pub fn is_on(&self) -> bool {
        self.is_hovered || self.is_held || self.moment.is_some()
    }

    fn hover(&mut self, is_hovered: bool, has_menu: bool) {
        self.is_held = !is_hovered && has_menu && self.is_on();
        self.is_hovered = is_hovered;
    }

    /// The menu is closed.
    pub fn let_go(&mut self) {
        self.is_held = false;
    }
}

impl Workspace {
    pub fn reveal_toolbar(&mut self, cx: &mut Context<Self>) {
        self.toolbar.moment = Some(moment(|workspace| &mut workspace.toolbar, cx));
        cx.notify();
    }

    pub fn reveal_pane_header(&mut self, cx: &mut Context<Self>) {
        self.pane_header.moment = Some(moment(|workspace| &mut workspace.pane_header, cx));
        cx.notify();
    }
}

fn moment(which: fn(&mut Workspace) -> &mut Reveal, cx: &mut Context<Workspace>) -> Task<()> {
    cx.spawn(async move |workspace, cx| {
        cx.background_executor().timer(A_MOMENT).await;
        // It fails only when the window has closed.
        let _ = workspace.update(cx, |workspace, cx| {
            which(workspace).moment = None;
            cx.notify();
        });
    })
}

/// Tells the toolbar when the pointer is over this element.
pub fn calls_toolbar(
    element: Stateful<Div>,
    workspace: &Entity<Workspace>,
    cx: &App,
) -> Stateful<Div> {
    if Settings::get(cx).toolbar_shown != ShownWhen::OnHover {
        return element;
    }
    let workspace = workspace.clone();
    element.on_hover(move |is_hovered, _, cx| {
        workspace.update(cx, |workspace, cx| {
            let has_menu = workspace.popup().is_some();
            workspace.toolbar.hover(*is_hovered, has_menu);
            cx.notify();
        })
    })
}

/// How much of the toolbar is on screen, from 0 to 1.
pub fn toolbar_share(workspace: &Entity<Workspace>, window: &mut Window, cx: &mut App) -> f32 {
    let settings = Settings::get(cx);
    let is_on = settings.toolbar_shown == ShownWhen::Always || workspace.read(cx).toolbar.is_on();
    let share = if is_on { 1. } else { 0. };
    let policy = Motion::SidebarFold.transition(settings.animation);
    transition("toolbar-share", share, policy, window, cx)
}

/// The bar over the panes. Without it, only the edge that calls it.
pub fn floating_bar(
    workspace: &Entity<Workspace>,
    bar: impl IntoElement,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let share = toolbar_share(workspace, window, cx);
    let height = Metrics::get(cx).bar_height;
    let is_below = Settings::get(cx).toolbar_placement == ToolbarPlacement::Below;
    let theme = Theme::get(cx);
    let shadows = Elevation::Popup.shadows(theme.dark, hairline(window));
    // Opaque: the panes are under it.
    let bar = div()
        .absolute()
        .left_0()
        .w_full()
        .h(height)
        .bg(theme.surfaces.window.alpha(1.))
        .shadow(shadows)
        .child(bar);
    let hidden = -height * (1. - share);
    let bar = match is_below {
        true => bar.bottom(hidden),
        false => bar.top(hidden),
    };
    let place = div()
        .id("toolbar-edge")
        .absolute()
        .left_0()
        .w_full()
        .h(EDGE.max(height * share))
        .when(share > 0., |place| place.occlude().child(bar));
    let place = match is_below {
        true => place.bottom_0(),
        false => place.top_0(),
    };
    calls_toolbar(place, workspace, cx).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_menu_keeps_the_toolbar_until_it_closes() {
        let mut toolbar = Reveal::default();
        toolbar.hover(false, true);
        assert!(!toolbar.is_on(), "a menu of a pane");
        toolbar.hover(true, false);
        toolbar.hover(false, true);
        assert!(toolbar.is_on());
        toolbar.let_go();
        assert!(!toolbar.is_on());
        toolbar.hover(true, false);
        toolbar.hover(false, false);
        assert!(!toolbar.is_on());
    }
}
