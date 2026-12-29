//! The popup of the window: the list of sessions, a menu, or the question before closing.

use super::{Named, Workspace};
use crate::actions::{self, Call, NotDone};
use crate::close_card::CloseCard;
use crate::menu::{Item, Menu};
use crate::session_popup::SessionPopup;
use dinorex_term_view::Target;
use gpui::{AppContext, Context, Entity, Pixels, Point, Window};
use rex_client::Origin;

/// A popup stays a little after it is closed, to fade out.
pub struct OpenPopup {
    pub popup: Popup,
    pub closing: bool,
}

#[derive(Clone)]
pub enum Popup {
    Sessions(Entity<SessionPopup>),
    Menu(Entity<Menu>),
    Close(Entity<CloseCard>),
}

impl Workspace {
    pub fn popup(&self) -> Option<&OpenPopup> {
        self.popup.as_ref()
    }

    pub(super) fn open_popup(&mut self, popup: Popup, cx: &mut Context<Self>) {
        self.popup = Some(OpenPopup {
            popup,
            closing: false,
        });
        cx.notify();
    }

    /// Opens the list of sessions under its button, or closes it.
    pub fn toggle_sessions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sessions_are_open() {
            return self.close_popup(window, cx);
        }
        let workspace = cx.entity();
        let popup = cx.new(|cx| SessionPopup::new(workspace, window, cx));
        self.open_popup(Popup::Sessions(popup), cx);
    }

    pub fn sessions_are_open(&self) -> bool {
        matches!(
            &self.popup,
            Some(OpenPopup {
                popup: Popup::Sessions(_),
                closing: false
            })
        )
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
        self.target = Some(pane.clone());
        let mut items = crate::menu::text_items(link, self, cx);
        items.extend(crate::menu::items(&pane, self, cx));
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
            return Err(NotDone::Unavailable("A question waits for the user."));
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
        let popup = self.popup.as_ref().map(|open| &open.popup);
        if matches!(popup, Some(Popup::Menu(_))) {
            self.close_popup(window, cx);
        }
    }

    pub fn close_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.target = None;
        let Some(open) = &mut self.popup else { return };
        if open.closing {
            return;
        }
        open.closing = true;
        self.asked = None;
        if self.rename.is_none() {
            self.take_focus(window, cx);
        }
        cx.notify();
    }

    /// The popup has faded out.
    pub fn drop_popup(&mut self) {
        self.popup.take_if(|open| open.closing);
    }
}
