//! The settings: a panel over the window, that stays as it was from one opening to the next.
//!
//! - `screen.rs`: the panel, with the list of pages beside the page.
//! - `page.rs`: the cards of a page. They come from the list in `dinorex_ui::settings::list`, so a
//!   setting that becomes ready there is here at once.
//! - `controls.rs`: the control of a setting.
//! - `search.rs`: the settings found on every page.
//! - `access/`: how other devices reach the server: Tailscale and pairing.
//! - `agents_page.rs`, `server_page.rs`, `hosts_page.rs`, `shortcuts_page.rs`, `themes.rs` and `theme_editor.rs`: what is not a list
//!   of settings.
//! - `mistakes.rs`: tells the user what is wrong in their files.
//!
//! # To add a page
//!
//! Give it a line in `Page`, with an icon in `nav.rs`. If it is more than its settings, add what
//! is above or below them in `Screen::before` and `Screen::after`.

mod access;
mod agent_status;
mod agents_page;
pub mod compatibility;
mod controls;
mod desktop_shortcuts;
mod diagnostics_page;
mod files;
mod ghostty;
mod hosts_page;
mod mistakes;
mod nav;
mod origins;
mod page;
mod pickers;
mod pictures;
mod route;
mod screen;
mod search;
mod server_page;
mod shortcuts_page;
mod theme_editor;
mod themes;

pub use controls::{change, names, theme_setting, try_value};
pub use desktop_shortcuts::program_path;
pub use files::{copy_debug_info, import_theme, open_file, short};
pub use mistakes::follow as follow_mistakes;
#[cfg(test)]
pub use origins::Origins;
pub use pickers::hosts_to_choose;
pub use route::Route;
pub use screen::Screen;
pub use shortcuts_page::copy_as_lua;
#[cfg(test)]
pub use shortcuts_page::what_ends;
pub use themes::preview as theme_preview;

use crate::hosts::{self, HostId};
use crate::window_frame::content_size;
use crate::workspace::Workspace;
use dinorex_ui::settings::list::Page;
use dinorex_ui::{Motion, Settings, Theme, load_fonts};
use gpui::{
    AnyElement, App, AppContext, Context, Entity, MouseButton, Window, deferred, div, hsla,
    prelude::*,
};
use gpui_base::motion::Presence;

/// The panel of a window, once it was opened.
#[derive(Default)]
pub struct Panel {
    screen: Option<Entity<Screen>>,
    is_open: bool,
}

/// What a shortcut does in the settings instead of its usual action.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Instead {
    Find,
    Back,
    Forward,
    Close,
}

fn instead(action: &str) -> Option<Instead> {
    Some(match action {
        "client.find.open" => Instead::Find,
        "client.navigate.back" => Instead::Back,
        "client.navigate.forward" => Instead::Forward,
        "client.close" | "client.tab.close" | "pane.close" => Instead::Close,
        _ => return None,
    })
}

/// The shortcuts that keep their usual action in the settings. The others are for the panes, that
/// the user does not see well.
pub fn lets(action: &str) -> bool {
    const NAMES: [&str; 7] = [
        "client.settings",
        "client.diagnostics",
        "client.agents.setup",
        "client.palette.toggle",
        "client.notice.dismiss",
        "client.shortcuts.edit",
        "client.theme.change",
    ];
    const STARTS: [&str; 3] = ["client.window.", "client.setting.", "client.appearance."];
    NAMES.contains(&action) || STARTS.iter().any(|start| action.starts_with(start))
}

/// Whether a shortcut does something in the settings that its action could not do now.
pub fn takes(action: &str) -> bool {
    instead(action).is_some()
}

impl Workspace {
    /// The settings, while they are open.
    pub fn settings(&self) -> Option<&Entity<Screen>> {
        self.panel.screen.as_ref().filter(|_| self.panel.is_open)
    }

    /// Without a route, the settings are where they were left.
    pub fn open_settings(
        &mut self,
        route: Option<Route>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_popup(window, cx);
        self.stop_sequence(cx);
        // The page of the server is about this computer, whatever host is on screen.
        let core = hosts::here(cx).unwrap_or(self.core()).clone();
        let screen = self.panel.screen.get_or_insert_with(|| {
            load_fonts(cx);
            let workspace = cx.weak_entity();
            cx.new(|cx| Screen::new(workspace, core, window, cx))
        });
        let (screen, was_open) = (screen.clone(), self.panel.is_open);
        self.panel.is_open = true;
        screen.update(cx, |screen, cx| {
            if !was_open {
                screen.opened(window, cx);
            }
            if let Some(route) = route {
                screen.go(route, window, cx);
            }
        });
        cx.notify();
    }

    /// The sheet of a host, or the page with all of them.
    pub fn edit_host(&mut self, host: Option<HostId>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(Some(Page::RemoteHosts.into()), window, cx);
        if let (Some(host), Some(screen)) = (host, self.settings().cloned()) {
            let page = screen.read(cx).hosts.clone();
            page.update(cx, |page, cx| page.edit(Some(host), window, cx));
        }
    }

    /// Shows the code that another device reads to reach the server of this computer.
    pub fn pair_device(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(Some(Page::Server.into()), window, cx);
        if let Some(screen) = self.settings().cloned() {
            let page = screen.read(cx).access.clone();
            page.update(cx, |page, cx| page.start_pairing(window, cx));
        }
    }

    /// The keyboard goes back to the panes.
    pub fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(screen) = self.settings().cloned() {
            self.panel.is_open = false;
            screen.update(cx, |screen, cx| screen.closed(cx));
            self.take_focus(window, cx);
            // The user sees the panes again.
            self.core().clone().update(cx, |_, cx| cx.notify());
            cx.notify();
        }
    }

    /// The shortcut opens the settings, and closes them again.
    pub fn toggle_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.settings().is_some() && self.picker().is_none() {
            true => self.close_settings(window, cx),
            false => self.open_settings(None, window, cx),
        }
    }

    /// Returns whether the settings did something else with this shortcut.
    pub fn use_in_settings(
        &mut self,
        action: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let (Some(screen), Some(instead)) = (self.settings().cloned(), instead(action)) else {
            return false;
        };
        if instead == Instead::Close {
            self.close_settings(window, cx);
            return true;
        }
        screen.update(cx, |screen, cx| match instead {
            Instead::Find => screen.find(window, cx),
            Instead::Back | Instead::Forward => screen.step(instead == Instead::Forward, cx),
            Instead::Close => {}
        });
        true
    }
}

/// The panel and the shade under it. A click on the shade closes the settings.
pub fn layer(
    workspace: &Entity<Workspace>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let panel = &workspace.read(cx).panel;
    let (screen, is_open) = (panel.screen.clone()?, panel.is_open);
    let motion = match is_open {
        true => Motion::PopupIn,
        false => Motion::PopupOut,
    };
    let presence = Presence::new("settings", is_open)
        .transition(motion.transition(Settings::get(cx).animation))
        .sample(window, cx);
    if !presence.should_render() {
        return None;
    }
    let shown = presence.progress;
    // A theme is chosen by its look on the terminals.
    let is_clear = screen.read(cx).page() == Page::Themes;
    let shade = match (is_clear, Theme::get(cx).dark) {
        (true, _) => 0.,
        (false, true) => 0.45,
        (false, false) => 0.25,
    };
    let size = screen::size(content_size(window));
    let workspace = workspace.clone();
    let layer = div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .opacity(shown)
        .bg(hsla(0., 0., 0., shade))
        .when(is_open, |layer| {
            layer
                .occlude()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    workspace.update(cx, |workspace, cx| workspace.close_settings(window, cx))
                })
        });
    // The terminals behind draw all the time, and the settings only when they change.
    let screen = screen.cached(gpui::StyleRefinement::default().size_full());
    let panel = div()
        .w(size.width)
        .h(size.height)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(screen);
    Some(deferred(layer.child(panel)).into_any_element())
}
