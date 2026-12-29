//! Links such as `rex://settings/terminal/cursor`, from another program, from a terminal or typed
//! by the user. Anyone can write one: it only shows a place that is already there. It never runs,
//! creates or changes anything.

use crate::request::Request;
use crate::settings::Route;
use crate::windows;
use crate::workspace::Workspace;
use dinorex_ui::{Notice, NoticeKind};
use gpui::{Context, Window};
use rex_client::{SessionId, WindowId};
use std::fmt;

const SCHEME: &str = "rex://";
/// No name of a place is longer.
const LONGEST: usize = 256;

#[derive(Clone, Debug, PartialEq)]
pub enum RexLink {
    /// The name of a page or of a setting: see [`Route::named`]. Empty for the page seen last.
    Settings(String),
    Session(SessionId),
    Tab(WindowId),
}

impl RexLink {
    /// Whether the text wants to be such a link.
    pub fn is_one(text: &str) -> bool {
        let start = text.get(..SCHEME.len());
        start.is_some_and(|start| start.eq_ignore_ascii_case(SCHEME))
    }

    /// `None` for a place that dinorex does not know.
    pub fn read(text: &str) -> Option<Self> {
        if !Self::is_one(text) || text.len() > LONGEST {
            return None;
        }
        let place = text[SCHEME.len()..].trim_end_matches('/');
        let (kind, name) = place.split_once('/').unwrap_or((place, ""));
        let is_id = !name.is_empty() && name.bytes().all(is_id_byte);
        match kind {
            "settings" if name.is_empty() || Route::named(name).is_some() => {
                Some(Self::Settings(name.to_owned()))
            }
            "session" if is_id => Some(Self::Session(SessionId::new(name))),
            "tab" if is_id => Some(Self::Tab(WindowId::new(name))),
            _ => None,
        }
    }
}

fn is_id_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"-_:".contains(&byte)
}

impl fmt::Display for RexLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Settings(name) if name.is_empty() => write!(f, "{SCHEME}settings"),
            Self::Settings(name) => write!(f, "{SCHEME}settings/{name}"),
            Self::Session(id) => write!(f, "{SCHEME}session/{id}"),
            Self::Tab(id) => write!(f, "{SCHEME}tab/{id}"),
        }
    }
}

impl Workspace {
    /// Shows the place, as soon as the server has told what it has. A tab or a session is looked
    /// for on the host that the window shows.
    pub fn open_rex_link(&mut self, link: RexLink, window: &mut Window, cx: &mut Context<Self>) {
        if let RexLink::Settings(name) = &link {
            return self.open_settings(Route::named(name), window, cx);
        }
        self.linked = Some(link);
        self.follow_rex_link(window, cx);
    }

    /// The same from the text of a link. It waits a moment: this window may be in an update.
    pub fn open_rex_text(&mut self, text: &str, cx: &mut Context<Self>) {
        match RexLink::read(text) {
            Some(link) => cx.defer(|cx| Request::OpenLink(link).answer(cx)),
            None => self.tell_closed(cx),
        }
    }

    pub(crate) fn follow_rex_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.core().read(cx).state().clone();
        if !state.is_connected() {
            return;
        }
        let Some(link) = self.linked.take() else {
            return;
        };
        self.close_settings(window, cx);
        let mut sessions = state.sessions.iter();
        match &link {
            RexLink::Session(id) if state.session(id).is_some() => self.show_session(id, cx),
            RexLink::Tab(id) => match sessions.find(|session| session.window(id).is_some()) {
                Some(session) => self.show_tab_of_link(&session.id, id, cx),
                None => self.tell_closed(cx),
            },
            _ => self.tell_closed(cx),
        }
    }

    fn show_tab_of_link(&mut self, session: &SessionId, tab: &WindowId, cx: &mut Context<Self>) {
        let host = self.core().read(cx).host().clone();
        match windows::holder(&host, tab, cx) {
            Some(window) => windows::activate(window, cx),
            None => self.go_to(session, tab, cx),
        }
    }

    fn tell_closed(&self, cx: &mut Context<Self>) {
        let notice = Notice::new(NoticeKind::Warning, "The Link Goes Nowhere")
            .detail("What it shows is closed, or on another host.");
        self.notify(notice, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_is_read_as_it_is_written() {
        for text in [
            "rex://settings",
            "rex://settings/terminal/cursor",
            "rex://settings/terminal.typography.size",
            "rex://session/session:0193-ab_c",
            "rex://tab/0193",
        ] {
            assert_eq!(RexLink::read(text).unwrap().to_string(), text);
        }
        let tab = Some(RexLink::Tab(WindowId::new("7")));
        assert_eq!(RexLink::read("REX://tab/7/"), tab);
    }

    #[test]
    fn nothing_else_is_a_place() {
        let long = format!("rex://tab/{}", "a".repeat(LONGEST));
        for text in [
            "",
            "rex:",
            "rex://",
            "https://a.b",
            "rex://run/ls",
            "rex://tab",
            "rex://tab/a b",
            "rex://tab/a/b",
            "rex://session/../x",
            "rex://settings/nothing",
            &long,
        ] {
            assert_eq!(RexLink::read(text), None, "{text:?}");
        }
    }
}
