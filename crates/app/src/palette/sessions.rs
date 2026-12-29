//! Change Session: choose a session, or type the name of a new one.

use super::{Choice, Content, GoTo, Scope, Then};
use crate::actions;
use crate::windows;
use crate::workspace::Workspace;
use dinorex_ui::picker::{Item, Kind, Mode, Page, Section};
use dinorex_ui::{Icon, Settings};
use gpui::{App, Context, Window};
use rex_client::SessionId;

pub const ID: &str = "sessions";
const NEW: &str = "new";

#[derive(Default)]
pub struct Sessions {
    typed: String,
    /// Under the button of the bar, not in the palette.
    is_small: bool,
}

impl Sessions {
    pub fn new(cx: &App) -> Self {
        Self {
            typed: String::new(),
            is_small: !Settings::get(cx).toolbar_placement.is_sidebar(),
        }
    }
}

impl Workspace {
    pub fn toggle_sessions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if Settings::get(cx).one_switcher {
            return self.toggle_page(GoTo::new(Scope::Sessions), None, window, cx);
        }
        let button = self.openers.sessions.clone();
        self.toggle_page(Sessions::new(cx), Some(button), window, cx);
    }

    /// The shortcut of New Session, while a name for it is typed in the list of sessions.
    pub(crate) fn new_typed_session(
        &mut self,
        action: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if action != "session.new" || !self.is_picking(ID) {
            return false;
        }
        let picker = self.picker().map(|(picker, _)| picker.read(cx));
        let name = picker.map(|picker| picker.text().trim().to_owned());
        self.close_palette(window, cx);
        self.new_session(name.filter(|name| !name.is_empty()), cx);
        true
    }
}

impl Content for Sessions {
    fn page(&self, workspace: &Workspace, cx: &App) -> Page {
        let core = workspace.core().read(cx);
        let state = core.state();
        let sessions = state.sessions.iter().map(|session| {
            let is_shown = workspace.session_id() == Some(&session.id);
            Item::new(session.id.to_string(), session.label.clone())
                .keywords(session.id.to_string())
                .checked(is_shown)
                .marked(!is_shown && core.session_wants_attention(session))
        });
        let mut sections = vec![Section::new(sessions.collect())];
        // A typed name has a row of its own that creates it.
        if self.typed.trim().is_empty() {
            let new = Item::new(NEW, "New Session").icon(Icon::SessionPlus);
            let new = match actions::shortcut("session.new", cx) {
                Some(keys) => new.shortcut(keys),
                None => new,
            };
            let new = match state.is_connected() {
                true => new,
                false => new.disabled("The Rex server is not connected."),
            };
            sections.push(Section::after_line(vec![new]));
        }
        let mode = Mode::OneOrText {
            confirm: "Create".into(),
        };
        let mut page = Page::new(ID, "Filter or create…", sections)
            .mode(mode)
            .action("window", "Open in New Window", "ctrl-shift-enter")
            .enter("Open");
        if !self.is_small {
            page.title = Some("Session".into());
        }
        page.numbered = true;
        page.starts_on_checked = true;
        page
    }

    fn kind(&self) -> Kind {
        match self.is_small {
            true => Kind::Popup,
            false => Kind::Palette,
        }
    }

    fn typed(&mut self, text: &str, _: &mut Workspace, _: &mut Context<Workspace>) {
        self.typed = text.to_owned();
    }

    fn choose(&mut self, choice: Choice, _: &mut Workspace, _: &mut Context<Workspace>) -> Then {
        match choice {
            Choice::Item(item) if item == NEW => Then::act(|w, _, cx| w.new_session(None, cx)),
            Choice::Item(item) => {
                let session = SessionId::new(&item);
                Then::act(move |w, _, cx| w.show_session(&session, cx))
            }
            Choice::Text(name) => {
                let name = name.trim().to_owned();
                Then::act(move |w, _, cx| w.new_session(Some(name), cx))
            }
            Choice::Action { item, .. } if item != NEW => {
                let session = SessionId::new(&item);
                Then::act(move |_, _, cx| cx.defer(move |cx| windows::open_session(&session, cx)))
            }
            Choice::Action { .. } | Choice::Items(_) => Then::Stay,
        }
    }
}
