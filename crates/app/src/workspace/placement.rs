//! Where the tabs are, and what the sidebar shows.

use super::Workspace;
use dinorex_ui::{Settings, ToolbarPlacement, update_settings};
use gpui::{App, Context, Pixels, px};
use rex_client::SessionId;

impl Workspace {
    pub fn is_collapsed(&self, session: &SessionId, cx: &App) -> bool {
        self.collapses(&self.core.read(cx).unique(session))
    }

    /// The same for a session of any host, by its [`Core::unique`](crate::core::Core::unique).
    pub fn collapses(&self, key: &str) -> bool {
        self.collapsed.contains(key)
    }

    pub fn toggle_collapsed(&mut self, key: &str, cx: &mut Context<Self>) {
        if !self.collapsed.remove(key) {
            self.collapsed.insert(key.to_owned());
        }
        self.remember(cx);
        cx.notify();
    }

    pub fn set_collapsed(&mut self, session: &SessionId, collapsed: bool, cx: &mut Context<Self>) {
        let key = self.core.read(cx).unique(session);
        if self.collapses(&key) != collapsed {
            self.toggle_collapsed(&key, cx);
        }
    }

    pub fn is_folded(&self) -> bool {
        self.folded
    }

    /// In a sidebar, folds it or opens it. With a bar, moves the tabs to a sidebar, and back the
    /// next time.
    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        let is_sidebar = Settings::get(cx).toolbar_placement.is_sidebar();
        if !is_sidebar || self.sidebar_is_for_now {
            self.toggle_placement(cx);
            self.sidebar_is_for_now = !is_sidebar;
        } else {
            self.folded = !self.folded;
            self.remember(cx);
            cx.notify();
        }
    }

    pub fn open_sidebar(&mut self, cx: &mut Context<Self>) {
        self.folded = false;
        if !Settings::get(cx).toolbar_placement.is_sidebar() {
            self.toggle_placement(cx);
        }
        self.remember(cx);
        cx.notify();
    }

    /// Moves the tabs between the bar and the sidebar.
    pub fn toggle_placement(&mut self, cx: &mut Context<Self>) {
        self.sidebar_is_for_now = false;
        let now = Settings::get(cx).toolbar_placement;
        let next = match now.is_sidebar() {
            true => {
                self.sidebar = now;
                self.bar
            }
            false => {
                self.bar = now;
                self.folded = false;
                self.sidebar
            }
        };
        update_settings(cx, |settings| settings.toolbar_placement = next);
        self.remember(cx);
        crate::windows::save(cx);
    }

    /// Puts the tabs there.
    pub fn place_tabs(&mut self, placement: ToolbarPlacement, cx: &mut Context<Self>) {
        self.sidebar_is_for_now = false;
        self.folded = false;
        match placement.is_sidebar() {
            true => self.sidebar = placement,
            false => self.bar = placement,
        }
        update_settings(cx, |settings| settings.toolbar_placement = placement);
        self.remember(cx);
        crate::windows::save(cx);
    }

    pub fn set_sidebar_width(&mut self, width: Pixels, cx: &mut Context<Self>) {
        update_settings(cx, |settings| settings.sidebar_width = width);
    }
}

/// The narrowest and widest sidebar. It never takes more than 60 % of the window.
pub fn clamp_sidebar(width: Pixels, window: Pixels) -> Pixels {
    const NARROWEST: Pixels = px(227.);
    const WIDEST: Pixels = px(480.);
    width.min(WIDEST).min(window * 0.6).max(NARROWEST)
}
