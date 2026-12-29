//! The popup of the window: a menu, a question, or Quick Look.

use super::{Named, Workspace};
use crate::actions::{self, Call, NotDone};
use crate::close_card::CloseCard;
use crate::hosts::HostId;
use crate::look::QuickLook;
use crate::menu::{Item, Menu};
use crate::sound::MicrophoneCard;
use dinorex_term_view::Target;
use dinorex_ui::{Metrics, Settings, ToolbarPlacement};
use gpui::{AppContext, Context, Entity, Pixels, Point, Window, point, px};
use rex_client::Origin;

const QUESTION: &str = "A question waits for the user.";

/// A popup stays a little after it is closed, to fade out.
pub struct OpenPopup {
    pub popup: Popup,
    pub closing: bool,
}

#[derive(Clone)]
pub enum Popup {
    Menu(Entity<Menu>),
    Close(Entity<CloseCard>),
    Look(Entity<QuickLook>),
    Microphone(Entity<MicrophoneCard>),
}

impl Workspace {
    pub fn popup(&self) -> Option<&OpenPopup> {
        self.popup.as_ref()
    }

    pub(crate) fn open_popup(&mut self, popup: Popup, cx: &mut Context<Self>) {
        self.activity_closes = true;
        self.hover_card = Default::default();
        self.popup = Some(OpenPopup {
            popup,
            closing: false,
        });
        cx.notify();
    }

    /// The question on screen.
    pub fn close_card(&self) -> Option<Entity<CloseCard>> {
        match self.popup.as_ref()? {
            OpenPopup {
                popup: Popup::Close(card),
                closing: false,
            } => Some(card.clone()),
            _ => None,
        }
    }

    /// The question about the microphone is on screen.
    pub fn is_asking_microphone(&self) -> bool {
        let popup = self.popup.as_ref().filter(|open| !open.closing);
        popup.is_some_and(|open| matches!(open.popup, Popup::Microphone(_)))
    }

    /// Opens the menu of a tab, of a session or of a pane.
    pub fn open_menu(
        &mut self,
        about: Named,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Named::Tab(_, tab) = &about
            && !self.selection.contains(tab)
        {
            self.selection.clear();
        }
        self.menu_host = None;
        self.target = Some(about.clone());
        let items = crate::menu::items(&about, self, cx);
        self.open_items(items, position, window, cx);
    }

    /// The menu of a pane, opened over its text, or over a link in it.
    pub fn open_terminal_menu(
        &mut self,
        pane: Named,
        link: Option<&Target>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu_host = None;
        self.target = Some(pane.clone());
        let mut items = crate::menu::text_items(link, self, cx);
        items.extend(crate::menu::items(&pane, self, cx));
        self.open_items(items, position, window, cx);
    }

    pub fn open_activity_menu(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu_host = None;
        self.target = None;
        let items = crate::menu::activity_items(self, cx);
        self.open_items(items, position, window, cx);
    }

    pub fn open_host_menu(
        &mut self,
        host: &HostId,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.target = None;
        self.menu_host = Some(host.clone());
        let items = crate::menu::host_items(host, self, cx);
        self.open_items(items, position, window, cx);
    }

    /// Without position: over the foot of the sidebar.
    pub fn open_filter_menu(
        &mut self,
        position: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu_host = None;
        self.target = None;
        let position = position.unwrap_or_else(|| {
            let size = window.viewport_size();
            let right = Settings::get(cx).toolbar_placement == ToolbarPlacement::Right;
            let foot = size.height - Metrics::get(cx).sidebar_footer;
            point(if right { size.width } else { px(0.) }, foot)
        });
        let items = crate::menu::filter_items(self, cx);
        self.open_items(items, position, window, cx);
    }

    /// The host that the open menu is about.
    pub fn host_of_menu(&self) -> Option<&HostId> {
        self.menu_host.as_ref()
    }

    pub fn open_setting_menu(
        &mut self,
        setting: &'static str,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu_host = None;
        self.target = None;
        let items = crate::menu::setting_items(setting, self, cx);
        self.open_items(items, position, window, cx);
    }

    pub fn open_theme_menu(
        &mut self,
        theme: &str,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu_host = None;
        self.target = None;
        let items = crate::menu::theme_items(theme, self, cx);
        self.open_items(items, position, window, cx);
    }

    /// The menu of a button that the user can hide. `setting`: the one that has the hidden ones.
    pub fn open_button_menu(
        &mut self,
        setting: &'static str,
        button: &'static str,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu_host = None;
        self.target = None;
        let items = crate::menu::button_items(setting, button, self, cx);
        self.open_items(items, position, window, cx);
    }

    fn open_items(
        &mut self,
        items: Vec<Item>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let workspace = cx.entity();
        let here = self.target.as_ref().map(Named::session);
        let sessions = self.core.read(cx).state().sessions.iter();
        let others = sessions
            .filter(|session| Some(&session.id) != here)
            .map(|session| (session.id.clone(), session.label.clone().into()))
            .collect();
        let menu = cx.new(|cx| Menu::new(workspace, items, others, position, window, cx));
        self.open_popup(Popup::Menu(menu), cx);
    }

    /// Runs an action for a script. `about`: what it acts on, when it is not what has the focus.
    pub fn perform_about(
        &mut self,
        about: Option<Named>,
        origin: Origin,
        call: &Call,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), NotDone> {
        // Only the user answers a question, or goes on to something else.
        if self.is_asking() {
            return Err(NotDone::Unavailable(QUESTION));
        }
        if self.has_question(cx) && actions::takes_over(&call.name) {
            return Err(NotDone::Unavailable(QUESTION));
        }
        let about = about.map(|named| named.known(self.core.read(cx).rex()));
        if let Some(why) = about.as_ref().and_then(|named| self.missing(named, cx)) {
            return Err(NotDone::Unavailable(why));
        }
        let before = std::mem::replace(&mut self.target, about);
        let done = actions::perform_from(origin, self, call, window, cx);
        self.target = before;
        done
    }

    /// The action of the menu has run. It may have opened another popup, that stays.
    pub fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.target = None;
        self.menu_host = None;
        let popup = self.popup.as_ref().map(|open| &open.popup);
        if matches!(popup, Some(Popup::Menu(_))) {
            self.close_popup(window, cx);
        }
    }

    pub fn close_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.target = None;
        self.menu_host = None;
        let Some(open) = &mut self.popup else { return };
        if open.closing {
            return;
        }
        open.closing = true;
        self.asked = None;
        if matches!(open.popup, Popup::Close(_) | Popup::Microphone(_)) {
            self.show_questions(cx);
        }
        // The action of a menu can open a page.
        if self.list_mode().is_none() {
            self.take_focus(window, cx);
        }
        cx.notify();
    }

    /// The popup has faded out.
    pub fn drop_popup(&mut self) {
        self.popup.take_if(|open| open.closing);
        self.toolbar.let_go();
    }
}
