//! The Quick Terminal: a panel over all the apps, that slides from an edge of the screen.
//!
//! It is a window of dinorex that the compositor draws above the others (`layer-shell`), and that
//! shows one session, [`LABEL`]. The desktop has the shortcut: it runs `dinorex --quick-terminal`.
//!
//! The compositor chooses the screen. So the window first covers it all, with nothing drawn, only
//! to know its size. Then it takes the place of the panel.
//!
//! Where the focus follows the pointer, a window beside the panel would take the keyboard as soon
//! as the mouse moves. So the panel holds the keyboard, and the [`Backdrops`] notice the clicks
//! beside it. When the panel must stay open, it does not hold it.

mod backdrop;
mod place;

use crate::core::Core;
use crate::hosts::{self, HERE, HostId};
use crate::shell::{self, Shell};
use crate::window_frame::floating_frame;
use crate::windows::{self, WindowMemory};
use backdrop::Backdrops;
use dinorex_ui::{Motion, Notice, NoticeKind, QuickEdge, QuickScreen, QuickTerminal, Settings};
use gpui::layer_shell::KeyboardInteractivity;
use gpui::{
    AnyElement, App, Bounds, Context, DisplayId, Entity, IntoElement, Pixels, Size, Styled,
    Subscription, Task, Window, WindowBackgroundAppearance, WindowBounds, WindowDecorations,
    WindowHandle, WindowKind, WindowOptions, div, point, prelude::*, px, size,
};
use gpui_base::motion::Presence;
use std::time::Duration;

/// The name of its session.
pub const LABEL: &str = "quick-terminal";
/// The size before the compositor tells its own.
const UNKNOWN: Size<Pixels> = size(px(1.), px(1.));
/// It has gone after this, also where nothing is drawn, as on a screen that sleeps.
const LONGEST_SLIDE: Duration = Duration::from_millis(500);

/// The panel in its window.
pub struct Panel {
    /// The room on the screen, once it is known.
    screen: Option<Size<Pixels>>,
    settings: QuickTerminal,
    has_been_active: bool,
    backdrops: Backdrops,
    /// It slides out until the task ends.
    closing: Option<Task<()>>,
    _screens: Subscription,
}

/// Shows the panel, or hides it.
pub fn toggle(cx: &mut App) {
    let Some(shell) = open_shell(cx) else {
        return open_panel(cx);
    };
    change(shell, cx, |panel, window, cx| match panel.is_closing() {
        true => panel.come_back(window, cx),
        false => panel.hide(window, cx),
    });
}

/// Opens the panel, or brings it back while it leaves.
pub fn show(cx: &mut App) {
    let Some(shell) = open_shell(cx) else {
        return open_panel(cx);
    };
    change(shell, cx, |panel, window, cx| {
        if panel.is_closing() {
            panel.come_back(window, cx);
        }
    });
}

pub fn hide(cx: &mut App) {
    if let Some(shell) = open_shell(cx) {
        change(shell, cx, Panel::hide);
    }
}

/// The user goes to another window. The panel holds the keyboard, so it must go first, unless it
/// has to stay open.
pub fn give_way(cx: &mut App) {
    if Settings::get(cx).quick_terminal.close_unfocused {
        hide(cx);
    }
}

fn change(
    shell: WindowHandle<Shell>,
    cx: &mut App,
    change: impl FnOnce(&mut Panel, &mut Window, &mut Context<Shell>) + 'static,
) {
    // It may be in the middle of an update: its own shortcut can hide it.
    cx.defer(move |cx| {
        // It fails only when the window has just closed.
        let _ = shell.update(cx, |shell, window, cx| {
            if let Some(panel) = &mut shell.panel {
                change(panel, window, cx);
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

/// The room on the screen of the panel may have changed.
fn measure(cx: &mut App) {
    if let Some(shell) = open_shell(cx) {
        change(shell, cx, Panel::measure);
    }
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
    shell::notify(notice, cx);
}

fn open_panel(cx: &mut App) {
    let Some(core) = core(cx) else {
        return tell_no_host(cx);
    };
    if try_open(core, cx).is_ok() {
        return windows::stay_running(cx);
    }
    windows::show(cx);
    let title = "The Quick Terminal Does Not Work Here";
    let why = "Your desktop does not let an app draw over the others.";
    shell::notify(Notice::new(NoticeKind::Warning, title).detail(why), cx);
}

/// It fails on a desktop without `layer-shell`.
fn try_open(core: Entity<Core>, cx: &mut App) -> gpui::Result<()> {
    let settings = Settings::get(cx).quick_terminal;
    let display = match settings.screen {
        QuickScreen::Current => None,
        QuickScreen::First => cx.displays().first().map(|display| display.id()),
    };
    // Nothing is on screen yet: it takes the keyboard with its place.
    let keyboard = match settings.close_unfocused {
        true => KeyboardInteractivity::None,
        false => KeyboardInteractivity::OnDemand,
    };
    let options = WindowOptions {
        kind: WindowKind::LayerShell(place::covering(keyboard)),
        ..window_options(display)
    };
    let backdrops = Backdrops::open(&settings, display, cx)?;
    let memory = WindowMemory {
        quick: true,
        host: windows::remembered(core.read(cx).host()),
        ..WindowMemory::default()
    };
    let panel = Panel {
        screen: None,
        settings,
        has_been_active: false,
        backdrops,
        closing: None,
        _screens: cx.observe_displays(|_, cx| {
            if let Some(shell) = open_shell(cx) {
                change(shell, cx, Panel::follow_screens);
            }
        }),
    };
    shell::open_window(core, memory, Some(panel), options, cx)
}

impl Panel {
    pub fn follow(window: &mut Window, cx: &mut Context<Shell>) {
        cx.observe_window_bounds(window, |shell, window, cx| {
            if let Some(panel) = &mut shell.panel
                && panel.screen.is_none()
                && window.viewport_size() != UNKNOWN
            {
                panel.screen = Some(window.viewport_size());
                panel.pin(window);
            }
            cx.notify();
        })
        .detach();
        cx.observe_window_display(window, |_, _, cx| measure(cx))
            .detach();
        cx.observe_window_activation(window, |shell, window, cx| {
            let Some(panel) = &mut shell.panel else {
                return;
            };
            if window.is_window_active() {
                panel.has_been_active = true;
            } else if panel.has_been_active && panel.settings.close_unfocused {
                panel.hide(window, cx);
            }
        })
        .detach();
        cx.observe_global_in::<Settings>(window, |shell, window, cx| {
            let settings = Settings::get(cx).quick_terminal;
            if let Some(panel) = &mut shell.panel
                && panel.settings != settings
            {
                panel.settings = settings;
                panel.pin(window);
                panel.follow_screens(window, cx);
            }
        })
        .detach();
        cx.on_release(|shell, cx| {
            if let Some(panel) = shell.panel.take() {
                panel.backdrops.close(cx);
            }
        })
        .detach();
    }

    pub fn is_closing(&self) -> bool {
        self.closing.is_some()
    }

    fn hide(&mut self, window: &mut Window, cx: &mut Context<Shell>) {
        if !self.is_placed(window) {
            // There is nothing to see.
            return window.remove_window();
        }
        if self.is_closing() {
            return;
        }
        self.closing = Some(cx.spawn_in(window, async move |_, cx| {
            cx.background_executor().timer(LONGEST_SLIDE).await;
            // It fails only when the window has closed.
            let _ = cx.update(|window, _| window.remove_window());
        }));
        // The keyboard goes back at once.
        self.pin(window);
        windows::left(window.window_handle().window_id(), cx);
        cx.notify();
    }

    fn come_back(&mut self, window: &mut Window, cx: &mut Context<Shell>) {
        self.closing = None;
        self.has_been_active = false;
        self.pin(window);
        windows::used(window.window_handle().window_id(), cx);
        cx.notify();
    }

    fn follow_screens(&mut self, window: &mut Window, cx: &mut Context<Shell>) {
        self.backdrops.follow_screens(&self.settings, cx);
        self.measure(window, cx);
    }

    fn measure(&mut self, window: &mut Window, cx: &mut Context<Shell>) {
        let Some(display) = window.display(cx) else {
            return;
        };
        let room = self.backdrops.room_on(display.id(), cx);
        if room.is_some() && room != self.screen {
            self.screen = room;
            self.pin(window);
            cx.notify();
        }
    }

    fn keyboard(&self) -> KeyboardInteractivity {
        match self.settings.close_unfocused {
            _ if self.is_closing() => KeyboardInteractivity::None,
            true => KeyboardInteractivity::Exclusive,
            false => KeyboardInteractivity::OnDemand,
        }
    }

    fn pin(&self, window: &Window) {
        if let Some(screen) = self.screen {
            place::pin(window, &self.settings, screen, self.keyboard());
        }
    }

    /// False while the window still covers the screen, before it gets the size of the panel.
    fn is_placed(&self, window: &Window) -> bool {
        self.screen.is_some_and(|screen| {
            let size = window.viewport_size();
            size != screen || size == place::window_size(&self.settings, screen)
        })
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
        let presence = Presence::new("quick-terminal", !panel.is_closing()).transition(motion);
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
