//! The Quick Terminal: a panel over all the apps, that slides from an edge of the screen.
//!
//! It is a window of dinorex that the compositor draws above the others (`layer-shell`), and that
//! shows one session, [`LABEL`]. The desktop has the shortcut: it runs `dinorex --quick-terminal`.
//!
//! The compositor chooses the screen. So the window first covers it all, with nothing drawn, only
//! to know its size. Then it takes the place of the panel.
//!
//! Where the focus follows the pointer, a window beside the panel would take the keyboard as soon
//! as the mouse moves. So the panel holds the keyboard, and a [`Backdrop`] notices the clicks
//! beside it. When the panel must stay open, there is neither.

use crate::core::Core;
use crate::hosts::{self, HERE, HostId};
use crate::shell::Shell;
use crate::window_frame::{FLOATING_INSET, floating_frame};
use crate::windows::{self, WindowMemory};
use dinorex_ui::{Motion, Notice, NoticeKind, QuickEdge, QuickScreen, QuickTerminal, Settings};
use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use gpui::{
    AnyElement, App, Bounds, Context, DisplayId, Entity, IntoElement, MouseDownEvent, Pixels,
    Render, Size, Styled, Window, WindowBackgroundAppearance, WindowBounds, WindowDecorations,
    WindowHandle, WindowKind, WindowOptions, div, point, prelude::*, px, size,
};
use gpui_base::motion::Presence;

/// The name of its session.
pub const LABEL: &str = "quick-terminal";
/// Between the panel and its edge of the screen.
const GAP: Pixels = px(8.);
/// Smaller, it has no room for a prompt.
const SMALLEST: f32 = 0.2;
/// The size before the compositor tells its own.
const UNKNOWN: Size<Pixels> = size(px(1.), px(1.));

/// The panel in its window.
pub struct Panel {
    /// The room on the screen, once it is known.
    screen: Option<Size<Pixels>>,
    settings: QuickTerminal,
    has_been_active: bool,
    backdrop: Option<WindowHandle<Backdrop>>,
    is_closing: bool,
}

/// Shows the panel, or hides it.
pub fn toggle(cx: &mut App) {
    let Some(shell) = open_shell(cx) else {
        return open_panel(cx);
    };
    change(shell, cx, |panel| panel.is_closing = !panel.is_closing);
}

fn change(shell: WindowHandle<Shell>, cx: &mut App, change: impl FnOnce(&mut Panel) + 'static) {
    // It may be in the middle of an update: its own shortcut can hide it.
    cx.defer(move |cx| {
        // It fails only when the window has just closed.
        let _ = shell.update(cx, |shell, _, cx| {
            if let Some(panel) = &mut shell.panel {
                change(panel);
                cx.notify();
            }
        });
    });
}

fn open_shell(cx: &App) -> Option<WindowHandle<Shell>> {
    let id = windows::quick(cx)?;
    let mut all = cx.windows().into_iter();
    let window = all.find(|window| window.window_id() == id)?;
    window.downcast::<Shell>()
}

/// Covers the screen under the panel. It draws nothing, and a click on it hides the panel.
pub struct Backdrop;

impl Render for Backdrop {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let hide = |_: &MouseDownEvent, _: &mut Window, cx: &mut App| {
            if let Some(shell) = open_shell(cx) {
                change(shell, cx, |panel| panel.is_closing = true);
            }
        };
        div().size_full().on_any_mouse_down(hide)
    }
}

/// `None` when it does not open: the panel works without it.
fn open_backdrop(display: Option<DisplayId>, cx: &mut App) -> Option<WindowHandle<Backdrop>> {
    let options = WindowOptions {
        kind: WindowKind::LayerShell(layer(None, KeyboardInteractivity::None)),
        focus: false,
        ..window_options(display)
    };
    cx.open_window(options, |_, cx| cx.new(|_| Backdrop)).ok()
}

/// A window that the compositor sizes.
fn window_options(display_id: Option<DisplayId>) -> WindowOptions {
    let bounds = Bounds::new(point(px(0.), px(0.)), UNKNOWN);
    WindowOptions {
        titlebar: None,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        display_id,
        app_id: Some("dinorex".into()),
        window_background: WindowBackgroundAppearance::Transparent,
        window_decorations: Some(WindowDecorations::Client),
        ..Default::default()
    }
}

fn keyboard(settings: &QuickTerminal) -> KeyboardInteractivity {
    match settings.close_unfocused {
        true => KeyboardInteractivity::Exclusive,
        false => KeyboardInteractivity::OnDemand,
    }
}

fn open_panel(cx: &mut App) {
    let Some(core) = core(cx) else {
        return tell_no_host(cx);
    };
    let settings = Settings::get(cx).quick_terminal;
    let display = match settings.screen {
        QuickScreen::Current => None,
        QuickScreen::First => cx.displays().first().map(|display| display.id()),
    };
    let options = WindowOptions {
        kind: WindowKind::LayerShell(layer(None, keyboard(&settings))),
        ..window_options(display)
    };
    let backdrop = settings.close_unfocused.then(|| open_backdrop(display, cx));
    let memory = WindowMemory {
        quick: true,
        host: windows::remembered(core.read(cx).host()),
        ..WindowMemory::default()
    };
    let panel = Panel {
        screen: None,
        settings,
        has_been_active: false,
        backdrop: backdrop.flatten(),
        is_closing: false,
    };
    crate::shell::open_window(core, memory, Some(panel), options, cx);
}

/// The host of its session: this computer, unless the settings name another one. `None`: there is
/// no host with this name.
pub fn host(cx: &App) -> Option<HostId> {
    match Settings::get(cx).quick_terminal_host.trim() {
        "" => Some(HERE),
        name => hosts::named(name, cx).map(|host| host.id.clone()),
    }
}

/// A host that is not connected gets a client too: the panel says so, and never shows another
/// computer in its place.
fn core(cx: &mut App) -> Option<Entity<Core>> {
    host(cx).and_then(|host| hosts::core_to_show(&host, cx))
}

/// Says why the panel does not open.
fn tell_no_host(cx: &mut App) {
    let name = Settings::get(cx).quick_terminal_host.clone();
    let title = "The Quick Terminal Has No Host";
    let notice = Notice::new(NoticeKind::Error, title)
        .detail(format!(
            "No host is named {name}. Choose one in the settings."
        ))
        .about("quick-terminal");
    windows::show(cx);
    crate::shell::notify(notice, cx);
}

/// Between the four edges, the margins say where the panel is.
fn layer(
    margin: Option<(Pixels, Pixels, Pixels, Pixels)>,
    keyboard_interactivity: KeyboardInteractivity,
) -> LayerShellOptions {
    LayerShellOptions {
        namespace: "dinorex-quick-terminal".to_owned(),
        layer: Layer::Overlay,
        anchor: Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
        margin,
        keyboard_interactivity,
        ..Default::default()
    }
}

/// The panel on a screen with this room.
fn place(settings: &QuickTerminal, screen: Size<Pixels>) -> Bounds<Pixels> {
    let along = |length: Pixels, share: f32| {
        let most = length - GAP * 2.;
        (length * share.clamp(SMALLEST, 1.)).min(most).round()
    };
    let panel = size(
        along(screen.width, settings.width),
        along(screen.height, settings.height),
    );
    let middle = point(
        ((screen.width - panel.width) / 2.).round(),
        ((screen.height - panel.height) / 2.).round(),
    );
    let origin = match settings.edge {
        QuickEdge::Top => point(middle.x, GAP),
        QuickEdge::Bottom => point(middle.x, screen.height - panel.height - GAP),
        QuickEdge::Left => point(GAP, middle.y),
        QuickEdge::Right => point(screen.width - panel.width - GAP, middle.y),
    };
    Bounds::new(origin, panel)
}

/// Around the window: the panel with its shadow, which can go past the edge of the screen.
fn margins(panel: Bounds<Pixels>, screen: Size<Pixels>) -> (Pixels, Pixels, Pixels, Pixels) {
    (
        panel.top() - FLOATING_INSET,
        screen.width - panel.right() - FLOATING_INSET,
        screen.height - panel.bottom() - FLOATING_INSET,
        panel.left() - FLOATING_INSET,
    )
}

impl Panel {
    pub fn follow(window: &mut Window, cx: &mut Context<Shell>) {
        cx.observe_window_bounds(window, |shell, window, cx| {
            if let Some(panel) = &mut shell.panel
                && panel.screen.is_none()
                && window.viewport_size() != UNKNOWN
            {
                panel.screen = Some(window.viewport_size());
                panel.apply(window);
            }
            cx.notify();
        })
        .detach();
        cx.observe_window_activation(window, |shell, window, cx| {
            let Some(panel) = &mut shell.panel else {
                return;
            };
            if window.is_window_active() {
                panel.has_been_active = true;
            } else if panel.has_been_active && panel.settings.close_unfocused {
                panel.is_closing = true;
                cx.notify();
            }
        })
        .detach();
        cx.observe_global_in::<Settings>(window, |shell, window, cx| {
            let settings = Settings::get(cx).quick_terminal;
            if let Some(panel) = &mut shell.panel
                && panel.settings != settings
            {
                panel.settings = settings;
                panel.apply(window);
            }
        })
        .detach();
        cx.on_release(|shell, cx| {
            let backdrop = shell.panel.take().and_then(|panel| panel.backdrop);
            if let Some(backdrop) = backdrop {
                // It fails only when it has closed too.
                let _ = backdrop.update(cx, |_, window, _| window.remove_window());
            }
        })
        .detach();
    }

    fn apply(&self, window: &Window) {
        let Some(screen) = self.screen else { return };
        let panel = place(&self.settings, screen);
        window.set_layer_shell(&layer(
            Some(margins(panel, screen)),
            keyboard(&self.settings),
        ));
        let shadow = point(FLOATING_INSET, FLOATING_INSET);
        window.set_input_region(Some(&[Bounds::new(shadow, panel.size)]));
    }

    /// Whether the window has the size of the panel.
    fn is_placed(&self, window: &Window) -> bool {
        let Some(screen) = self.screen else {
            return false;
        };
        let shadow = FLOATING_INSET * 2.;
        let panel = place(&self.settings, screen).size + size(shadow, shadow);
        let off = window.viewport_size() - panel;
        off.width.abs() < px(2.) && off.height.abs() < px(2.)
    }
}

impl Shell {
    /// The window of the panel, with the content somewhere between the edge and its place.
    pub fn slide(
        &mut self,
        content: impl IntoElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let empty = || div().size_full().into_any_element();
        let Some(panel) = &self.panel else {
            return empty();
        };
        if !panel.is_placed(window) {
            return empty();
        }
        let motion = Motion::QuickTerminal.transition(Settings::get(cx).animation);
        let presence = Presence::new("quick-terminal", !panel.is_closing).transition(motion);
        let presence = presence.sample(window, cx);
        if !presence.should_render() {
            window.remove_window();
            return empty();
        }
        let hidden = 1. - presence.progress;
        let all = window.viewport_size();
        let frame = floating_frame(content, window, cx);
        let frame = match panel.settings.edge {
            QuickEdge::Top => frame.top(-all.height * hidden),
            QuickEdge::Bottom => frame.top(all.height * hidden),
            QuickEdge::Left => frame.left(-all.width * hidden),
            QuickEdge::Right => frame.left(all.width * hidden),
        };
        div().size_full().child(frame).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Size<Pixels> = size(px(1000.), px(800.));

    fn pinned(edge: QuickEdge, width: f32, height: f32) -> Bounds<Pixels> {
        let settings = QuickTerminal {
            edge,
            width,
            height,
            ..QuickTerminal::default()
        };
        place(&settings, SCREEN)
    }

    #[test]
    fn it_is_against_its_edge_and_in_the_middle_of_it() {
        let at = |x: f32, y: f32| point(px(x), px(y));
        assert_eq!(pinned(QuickEdge::Top, 0.6, 0.5).origin, at(200., 8.));
        assert_eq!(pinned(QuickEdge::Bottom, 0.6, 0.5).origin, at(200., 392.));
        assert_eq!(pinned(QuickEdge::Left, 0.6, 0.5).origin, at(8., 200.));
        assert_eq!(pinned(QuickEdge::Right, 0.6, 0.5).origin, at(392., 200.));
    }

    #[test]
    fn it_stays_on_the_screen_and_big_enough() {
        let all = pinned(QuickEdge::Top, 1., 1.);
        assert_eq!(all.size, size(px(984.), px(784.)));
        assert_eq!(
            pinned(QuickEdge::Left, 0., 0.).size,
            size(px(200.), px(160.))
        );
    }

    #[test]
    fn the_margins_leave_the_panel_and_its_shadow() {
        let panel = pinned(QuickEdge::Top, 0.6, 0.5);
        let (top, right, bottom, left) = margins(panel, SCREEN);
        let window = size(SCREEN.width - left - right, SCREEN.height - top - bottom);
        let shadow = FLOATING_INSET * 2.;
        assert_eq!(window, panel.size + size(shadow, shadow));
        assert_eq!(top, px(8.) - FLOATING_INSET);
    }
}
