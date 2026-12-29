//! Change Session: choose a session, or type the name of a new one.

use super::{AddHost, Choice, Content, GoTo, HostList, Scope, Then, go_to};
use crate::actions;
use crate::core::Core;
use crate::hosts;
use crate::workspace::Workspace;
use dinorex_ui::picker::{Item, Kind, Mode, Page, Section};
use dinorex_ui::{Icon, Settings};
use gpui::{App, Context, Window};

pub const ID: &str = "sessions";
const NEW: &str = "new";
const ON_HOST: &str = "new-on-host";
const ADD_HOST: &str = "add-host";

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

/// The sessions of a host, under its name when there are several.
fn of_host(core: &Core, workspace: &Workspace, cx: &App) -> Section {
    let is_current = core.host() == workspace.host(cx);
    let sessions = core.state().sessions.iter().map(|session| {
        let is_shown = is_current && workspace.session_id() == Some(&session.id);
        let id = format!("session:{}", core.unique(&session.id));
        Item::new(id, session.label.clone())
            .keywords(session.id.to_string())
            .checked(is_shown)
            .marked(!is_shown && core.session_wants_attention(session))
    });
    match hosts::name_among_others(core.host(), cx) {
        Some(host) => Section::titled(host, sessions.collect()),
        None => Section::new(sessions.collect()),
    }
}

impl Content for Sessions {
    fn page(&self, workspace: &Workspace, cx: &App) -> Page {
        let mut sections: Vec<_> = hosts::cores(cx)
            .map(|core| of_host(core.read(cx), workspace, cx))
            .collect();
        // A typed name has a row of its own that creates it.
        if self.typed.trim().is_empty() {
            let new = Item::new(NEW, "New Session").icon(Icon::SessionPlus);
            let new = match actions::shortcut("session.new", cx) {
                Some(keys) => new.shortcut(keys),
                None => new,
            };
            let new = match actions::why_not(&"session.new".into(), workspace, cx) {
                None => new,
                Some(why) => new.disabled(why),
            };
            let mut items = vec![new];
            if hosts::has_remote(cx) {
                let on_host = Item::new(ON_HOST, "New Session on Host…").icon(Icon::Server);
                items.push(on_host.opens_page());
            }
            let add = Item::new(ADD_HOST, "Add Remote Host…").icon(Icon::HostPlus);
            items.push(add.opens_page());
            sections.push(Section::after_line(items));
        } else if hosts::has_remote(cx) {
            let on_host = Item::new(ON_HOST, "Create on Host…").icon(Icon::Server);
            sections.push(Section::with_text(vec![on_host.opens_page()]));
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

    fn choose(&mut self, choice: Choice, _: &mut Workspace, cx: &mut Context<Workspace>) -> Then {
        match choice {
            Choice::Item(item) if item == NEW => Then::act(|w, window, cx| {
                drop(actions::perform(w, &"session.new".into(), window, cx));
            }),
            Choice::Item(item) if item == ON_HOST => {
                Then::Open(Box::new(HostList::for_session(&self.typed)))
            }
            Choice::Item(item) if item == ADD_HOST => Then::Open(Box::new(AddHost::default())),
            Choice::Item(item) => go_to::go(&item, cx),
            Choice::Text(name) => {
                let name = name.trim().to_owned();
                Then::act(move |w, _, cx| w.new_session(Some(name), cx))
            }
            Choice::Action { item, .. } if ![NEW, ON_HOST, ADD_HOST].contains(&&*item) => {
                go_to::open_in_window(&item)
            }
            Choice::Action { .. } | Choice::Items(_) => Then::Stay,
        }
    }
}
