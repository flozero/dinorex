//! The main window: the tabs in a bar or in a sidebar, and the panes.

use crate::actions::RunCall;
use crate::activity;
use crate::bar::TabBar;
use crate::core::Core;
use crate::drag;
use crate::hints;
use crate::hover_card;
use crate::palette;
use crate::panes::{FOLDED_BUTTON_ROOM, PaneArea};
use crate::quick_terminal::Panel;
use crate::reveal::floating_bar;
use crate::server_view::{empty_view, lost_connection};
use crate::settings;
use crate::sidebar::Sidebar;
use crate::sound::signs;
use crate::swipe;
use crate::window_frame::{FLOATING_INSET, content_size, window_frame};
use crate::windows::{self, WindowMemory};
use crate::workspace::{Popup, Workspace};
use dinorex_ui::settings::ShownWhen;
use dinorex_ui::{
    Icon, Metrics, Motion, Notice, Settings, Theme, ToolbarPlacement, Tooltip,
    follow_system_appearance, icon_button,
};
use gpui::{
    AnyElement, App, Bounds, Context, Edges, Entity, IntoElement, KeyDownEvent, MouseButton,
    ParentElement, Pixels, Render, SharedString, Size, StyleRefinement, Styled, Window,
    WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowHandle, WindowOptions,
    deferred, div, prelude::*, px, size,
};
use gpui_base::motion::{Presence, transition};

/// Opens a window that shows what is remembered of it.
pub fn open(core: Entity<Core>, memory: WindowMemory, cx: &mut App) {
    let shadow = FLOATING_INSET * 2.;
    let bounds = Bounds::centered(None, size(px(1060.) + shadow, px(650.) + shadow), cx);
    let options = WindowOptions {
        titlebar: None,
        window_bounds: Some(match memory.fullscreen {
            true => WindowBounds::Fullscreen(bounds),
            false => WindowBounds::Windowed(bounds),
        }),
        window_min_size: Some(size(px(480.), px(480.))),
        app_id: Some("dinorex".into()),
        window_background: WindowBackgroundAppearance::Transparent,
        window_decorations: Some(WindowDecorations::Client),
        ..Default::default()
    };
    if let Err(error) = open_window(core, memory, None, options, cx) {
        eprintln!("dinorex: the window does not open: {error}");
    }
}

/// `panel`: the window is the Quick Terminal.
pub fn open_window(
    core: Entity<Core>,
    memory: WindowMemory,
    panel: Option<Panel>,
    options: WindowOptions,
    cx: &mut App,
) -> gpui::Result<()> {
    cx.open_window(options, |window, cx| {
        // Before the compositor asks for the first size.
        window.set_client_inset(FLOATING_INSET);
        follow_system_appearance(window, cx);
        let workspace = cx.new(|cx| Workspace::new(core, memory, window, cx));
        cx.new(|cx| Shell::new(workspace, panel, window, cx))
    })?;
    for notice in windows::take_notices(cx) {
        notify(notice, cx);
    }
    Ok(())
}

/// Shows a notice in the window used last, or in the next one that opens.
pub fn notify(notice: Notice, cx: &mut App) {
    // That window may be in the middle of an update.
    cx.defer(move |cx| {
        let window = windows::last(cx).and_then(|window| window.downcast::<Shell>());
        let Some(window) = window.filter(|window| !is_closing(window, cx)) else {
            return windows::keep_notice(notice, cx);
        };
        // It fails only when the window has just closed.
        let _ = window.update(cx, |shell, _, cx| {
            shell
                .workspace
                .update(cx, |workspace, cx| workspace.notify(notice, cx))
        });
    });
}

fn is_closing(window: &WindowHandle<Shell>, cx: &App) -> bool {
    let panel = window.read(cx).ok().and_then(|shell| shell.panel.as_ref());
    panel.is_some_and(Panel::is_closing)
}

/// Whether a notice on this topic is still there, in any window or for the next one.
pub fn has_notice(topic: &str, cx: &App) -> bool {
    let mut shells = cx.windows().into_iter().filter_map(|window| {
        let shell = window.downcast::<Shell>()?;
        shell.read(cx).ok()
    });
    let is_shown = shells.any(|shell| {
        let notices = shell.workspace.read(cx).notices();
        notices.read(cx).has_topic(topic)
    });
    is_shown || windows::keeps_notice(topic, cx)
}

/// What the notices on this topic said is over, in every window.
pub fn dismiss(topic: impl Into<SharedString>, cx: &mut App) {
    let topic = topic.into();
    cx.defer(move |cx| {
        windows::dismiss_kept(&topic, cx);
        for window in cx.windows() {
            let Some(window) = window.downcast::<Shell>() else {
                continue;
            };
            // It fails only when the window has just closed.
            let _ = window.update(cx, |shell, _, cx| {
                let notices = shell.workspace.read(cx).notices().clone();
                notices.update(cx, |notices, cx| notices.dismiss_topic(&topic, cx));
            });
        }
    });
}

pub struct Shell {
    pub workspace: Entity<Workspace>,
    bar: Entity<TabBar>,
    sidebar: Entity<Sidebar>,
    panes: Entity<PaneArea>,
    /// Only in the window of the Quick Terminal.
    pub panel: Option<Panel>,
}

/// How much of the bar and of the sidebar is on screen, from 0 to 1 for each side.
struct Shares {
    above: f32,
    below: f32,
    left: f32,
    right: f32,
}

impl Shares {
    /// The shares once nothing moves any more.
    fn last(shown: Option<ToolbarPlacement>) -> Self {
        let share = |side: ToolbarPlacement| if shown == Some(side) { 1. } else { 0. };
        Self {
            above: share(ToolbarPlacement::Above),
            below: share(ToolbarPlacement::Below),
            left: share(ToolbarPlacement::Left),
            right: share(ToolbarPlacement::Right),
        }
    }

    /// The room between the bar and the sidebar, and in it the margins of the panes. A side
    /// without bar nor sidebar has the full margin.
    fn room(&self, full: Size<Pixels>, cx: &App) -> (Size<Pixels>, Edges<Pixels>) {
        let metrics = Metrics::get(cx);
        let bar = metrics.bar_height * (self.above + self.below);
        let side = Settings::get(cx).sidebar_width * (self.left + self.right);
        let margin = |share: f32| metrics.pane_margin * (1. - share);
        let margins = Edges {
            top: margin(self.above),
            bottom: margin(self.below),
            left: margin(self.left),
            right: margin(self.right),
        };
        (size(full.width - side, full.height - bar), margins)
    }

    /// They change little by little when the tabs go to another side, or the sidebar folds.
    fn now(shown: Option<ToolbarPlacement>, window: &mut Window, cx: &mut App) -> Self {
        use ToolbarPlacement::*;
        let style = Settings::get(cx).animation;
        let mut share = |side: ToolbarPlacement, id: &'static str| {
            let policy = Motion::SidebarFold.transition(style);
            let share = if shown == Some(side) { 1. } else { 0. };
            transition(id, share, policy, window, cx)
        };
        Self {
            above: share(Above, "share-above"),
            below: share(Below, "share-below"),
            left: share(Left, "share-left"),
            right: share(Right, "share-right"),
        }
    }
}

impl Shell {
    #[cfg(test)]
    pub fn sidebar(&self) -> &Entity<Sidebar> {
        &self.sidebar
    }

    fn new(
        workspace: Entity<Workspace>,
        panel: Option<Panel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        if panel.is_some() {
            Panel::follow(window, cx);
        }
        cx.observe(&workspace, |_, _, cx| cx.notify()).detach();
        cx.observe(&drag::drag(cx), |_, _, cx| cx.notify()).detach();
        Self {
            bar: cx.new(|cx| TabBar::new(workspace.clone(), cx)),
            sidebar: cx.new(|cx| Sidebar::new(workspace.clone(), cx)),
            panes: cx.new(|cx| PaneArea::new(workspace.clone(), window, cx)),
            workspace,
            panel,
        }
    }

    /// Escape puts back what the mouse holds.
    fn escape(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key != "escape" {
            return;
        }
        let in_bar = self.bar.update(cx, |bar, cx| bar.cancel_drag(cx));
        let in_sidebar = self
            .sidebar
            .update(cx, |sidebar, cx| sidebar.cancel_drag(cx));
        // The panes put back what the drag carries: it must still say it.
        let in_panes = self.panes.update(cx, |panes, cx| panes.cancel_hold(cx));
        let carried = drag::drag(cx).update(cx, |drag, cx| drag.cancel(cx));
        let host = cx.stop_active_drag(window);
        if in_bar || in_sidebar || in_panes || carried || host {
            cx.stop_propagation();
        }
    }

    /// The panes with their margins.
    fn panes(
        &self,
        full: Size<Pixels>,
        shares: &Shares,
        last: &Shares,
        folded: bool,
        window: &Window,
        cx: &mut App,
    ) -> AnyElement {
        let metrics = Metrics::get(cx);
        let (area, margins) = shares.room(full, cx);
        let (last_area, last_margins) = last.room(full, cx);
        let inner = |area: Size<Pixels>, margins: Edges<Pixels>| {
            size(
                area.width - margins.left - margins.right,
                area.height - margins.top - margins.bottom,
            )
        };

        let workspace = self.workspace.read(cx);
        let has_tabs = workspace.has_tabs(cx);
        let notices = workspace.notices().clone();
        let session = workspace.session(cx);
        let tab = session.as_ref().and_then(|session| workspace.tab(session));
        let has_tab = tab.is_some_and(|tab| !workspace.is_elsewhere(&tab.id, cx));
        let content = match has_tab {
            true => {
                // The button that opens the sidebar takes the place of its edge.
                let free = |side: ToolbarPlacement, share: f32| {
                    let on_side = Settings::get(cx).toolbar_placement == side;
                    let share = if on_side && has_tabs { 1. - share } else { 0. };
                    FOLDED_BUTTON_ROOM * share
                };
                let corners = (
                    free(ToolbarPlacement::Left, shares.left),
                    free(ToolbarPlacement::Right, shares.right),
                );
                let (area, last) = (inner(area, margins), inner(last_area, last_margins));
                self.panes
                    .update(cx, |panes, cx| panes.set_room(area, last, corners, cx));
                self.panes.clone().into_any_element()
            }
            false => div()
                .size_full()
                .rounded(metrics.pane_radius)
                .overflow_hidden()
                .bg(Theme::get(cx).surfaces.pane)
                .child(empty_view(&self.workspace, cx))
                .into_any_element(),
        };
        // Without a tab, the pane already says it.
        let lost = has_tab
            .then(|| lost_connection(&self.workspace, window, cx))
            .flatten();
        let lost = lost.map(|lost| {
            let place = div().absolute().inset_0().flex().justify_center();
            place
                .px(metrics.pane_margin * 2.)
                .pt(margins.top + metrics.pane_header)
                .child(lost)
        });
        // In the middle of the line of the titles, where there is most often nothing.
        let signs = signs(window, cx).map(|signs| {
            let place = div().absolute().left_0().right_0().top(margins.top);
            place
                .h(metrics.pane_header)
                .px(metrics.pane_margin * 2.)
                .flex()
                .items_center()
                .justify_center()
                .child(signs)
        });
        let width = inner(area, margins).width;
        notices.update(cx, |notices, _| notices.width = width);
        let over = div()
            .absolute()
            .top(margins.top)
            .bottom(margins.bottom)
            .left(margins.left)
            .right(margins.right)
            .child(notices);
        // A question must stay over the settings, that can ask it.
        let over = match self.workspace.read(cx).settings().is_some() {
            true => deferred(over).with_priority(1).into_any_element(),
            false => over.into_any_element(),
        };
        div()
            .relative()
            .flex_none()
            .w(area.width)
            .h(area.height)
            .pt(margins.top)
            .pb(margins.bottom)
            .pl(margins.left)
            .pr(margins.right)
            .child(content)
            .children(lost)
            .children(signs)
            .child(over)
            .when(folded, |view| view.child(self.unfold_button(cx)))
            .into_any_element()
    }

    /// Opens the folded sidebar, from the corner where its own button was.
    fn unfold_button(&self, cx: &App) -> impl IntoElement + use<> {
        let metrics = Metrics::get(cx);
        let placement = Settings::get(cx).toolbar_placement;
        let workspace = self.workspace.clone();
        let tooltip = Tooltip::new("Toggle Sidebar")
            .shortcut(crate::actions::shortcut("client.sidebar.toggle", cx));
        let button = icon_button("unfold", Icon::Sidebar)
            .sidebar()
            .dot(workspace.read(cx).core().read(cx).wants_attention())
            .tooltip(tooltip)
            .on_click(move |_, _, cx| {
                workspace.update(cx, |workspace, cx| workspace.toggle_sidebar(cx))
            });
        // On the line of the title of the pane under it.
        let place = div()
            .absolute()
            .top(metrics.pane_margin)
            .h(metrics.pane_header)
            .pt(px(1.))
            .flex()
            .items_center();
        match placement {
            ToolbarPlacement::Right => place.right(metrics.pane_margin + px(4.)),
            _ => place.left(metrics.pane_margin + px(4.)),
        }
        .child(button)
    }

    fn popup(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.workspace.read(cx).popup()?;
        let (popup, closing) = (open.popup.clone(), open.closing);
        let id = match &popup {
            Popup::Menu(menu) => menu.entity_id(),
            Popup::Close(card) => card.entity_id(),
            Popup::Look(look) => look.entity_id(),
            Popup::Microphone(card) => card.entity_id(),
        };
        let motion = if closing {
            Motion::PopupOut
        } else {
            Motion::PopupIn
        };
        let presence = Presence::new(format!("popup-{id}"), !closing)
            .transition(motion.transition(Settings::get(cx).animation))
            .sample(window, cx);
        if !presence.should_render() {
            self.workspace
                .update(cx, |workspace, _| workspace.drop_popup());
            return None;
        }
        let shown = presence.progress;
        let view = match popup {
            Popup::Menu(menu) => div().opacity(shown).child(menu).into_any_element(),
            Popup::Look(look) => {
                look.update(cx, |look, _| look.visible = shown);
                let place = div().size_full().opacity(shown);
                place.child(look).into_any_element()
            }
            Popup::Microphone(card) => {
                card.update(cx, |card, _| card.shown = shown);
                card.into_any_element()
            }
            Popup::Close(card) => {
                card.update(cx, |card, _| card.shown = shown);
                card.into_any_element()
            }
        };
        // A click anywhere else only closes the popup.
        let dismiss = |workspace: &Entity<Workspace>| {
            let workspace = workspace.clone();
            move |_: &gpui::MouseDownEvent, window: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                workspace.update(cx, |workspace, cx| workspace.close_popup(window, cx));
            }
        };
        let layer = div().absolute().inset_0().when(!closing, |layer| {
            layer
                .occlude()
                .on_mouse_down(MouseButton::Left, dismiss(&self.workspace))
                .on_mouse_down(MouseButton::Right, dismiss(&self.workspace))
        });
        Some(deferred(layer.child(view)).into_any_element())
    }
}

/// The bar and the sidebar draw again only when they change, not at each frame of a terminal.
fn filled() -> StyleRefinement {
    StyleRefinement::default().size_full()
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let metrics = Metrics::get(cx);
        let full = content_size(window);
        let settings = Settings::get(cx);
        let sidebar_width = settings.sidebar_width;
        let workspace = self.workspace.read(cx);
        let placement = workspace.tabs_place(cx);
        let has_tabs = workspace.has_tabs(cx);
        let folded = has_tabs && workspace.is_folded() && placement.is_sidebar();
        // Over the panes, the bar takes no room.
        let is_hidden = workspace.toolbar_shown(cx) != ShownWhen::Always;
        let floats = has_tabs && is_hidden && !placement.is_sidebar();
        // Where the tabs are.
        let shown = (has_tabs && !folded && !floats).then_some(placement);
        let shares = Shares::now(shown, window, cx);

        let panes = self.panes(full, &shares, &Shares::last(shown), folded, window, cx);

        // Each side keeps its size and slides behind the edge of the window.
        let bar = |share: f32, above: bool| {
            let hidden = -metrics.bar_height * (1. - share);
            let bar = div()
                .absolute()
                .left_0()
                .w(full.width)
                .h(metrics.bar_height);
            let bar = if above {
                bar.top(hidden)
            } else {
                bar.bottom(hidden)
            };
            (share > 0.).then(|| bar.opacity(share).child(self.bar.clone().cached(filled())))
        };
        let side = |share: f32, left: bool| {
            let hidden = -sidebar_width * (1. - share);
            let side = div().absolute().top_0().w(sidebar_width).h(full.height);
            let side = if left {
                side.left(hidden)
            } else {
                side.right(hidden)
            };
            (share > 0.).then(|| {
                side.opacity(share)
                    .child(self.sidebar.clone().cached(filled()))
            })
        };
        let docked = bar(shares.above, true).or_else(|| bar(shares.below, false));
        let bar = match floats {
            true => {
                let bar = self.bar.clone().cached(filled());
                Some(floating_bar(&self.workspace, bar, window, cx))
            }
            false => docked.map(IntoElement::into_any_element),
        };
        let side = side(shares.left, true).or_else(|| side(shares.right, false));
        let popup = self.popup(window, cx);
        let hover_card = hover_card::layer(&self.workspace, window, cx);
        let activity = activity::layer(&self.workspace, window, cx);
        // Over the panes only.
        let around_panes = Edges {
            top: px(0.),
            right: sidebar_width * shares.right,
            bottom: metrics.bar_height * shares.below,
            left: sidebar_width * shares.left,
        };
        let hints = hints::layer(&self.workspace, around_panes, window, cx);
        let palette = palette::layer(&self.workspace, window, cx);
        let settings = settings::layer(&self.workspace, window, cx);

        let content = div()
            .id("workspace")
            .relative()
            .size_full()
            .child(
                div()
                    .absolute()
                    .left(sidebar_width * shares.left)
                    .top(metrics.bar_height * shares.above)
                    .child(panes)
                    .children(swipe::layer(&self.workspace, cx)),
            )
            .children(side)
            .children(bar)
            .children(settings)
            .children(hints)
            .children(popup)
            .children(activity)
            .children(hover_card)
            .children(palette)
            .children(drag::layer(&self.workspace, window, cx))
            .capture_key_down(cx.listener(Self::escape));
        let focus = self.workspace.read(cx).focus_handle().clone();
        let content = self.workspace.update(cx, |_, cx| {
            content
                .capture_key_down(cx.listener(Workspace::key_down))
                .capture_key_up(cx.listener(Workspace::key_up))
                .on_modifiers_changed(
                    cx.listener(|workspace, event, _, cx| workspace.hold_modifiers(event, cx)),
                )
                .on_action(cx.listener(|workspace, RunCall(call), window, cx| {
                    workspace.run_call(call, window, cx)
                }))
        });
        let content = content.track_focus(&focus);
        match self.panel {
            Some(_) => self.slide(content, window, cx),
            None => window_frame(content, window, cx).into_any_element(),
        }
    }
}
