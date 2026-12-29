//! Links such as `rex://settings/terminal/cursor`, from another program, from a terminal or typed
//! by the user. Anyone can write one: it only shows a place that is already there. It never runs,
//! creates or changes anything.

use crate::request::Request;
use crate::settings::Route;
use crate::windows;
use crate::workspace::Workspace;
use dinorex_ui::{Notice, NoticeKind};
use gpui::{App, Context, Global, Task, Window};
use rex_client::{SessionId, WindowId};
use std::fmt;
use std::time::{Duration, Instant};

const SCHEME: &str = "rex://";
/// No name of a place is longer.
const LONGEST: usize = 256;
/// Links that come faster than this are a flood, from a page or a program that went wrong.
const FLOOD: Duration = Duration::from_secs(2);
/// How often a link of a flood is shown.
const EVERY: Duration = Duration::from_secs(1);
/// A server that is well answers before this. After it, the user is told that the link waits.
const SILENCE: Duration = Duration::from_secs(1);
/// Then the link is dropped: later, the user does something else.
const PATIENCE: Duration = Duration::from_secs(9);
/// A notice on links takes the place of the one before.
const TOPIC: &str = "link";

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

#[derive(Default)]
struct Links {
    last: Option<Instant>,
    /// The next one to show, in a flood.
    waiting: Option<RexLink>,
}

impl Global for Links {}

/// Whether this link must bring the app in front. In a flood the window stays where it is, and
/// only the last link is shown, a moment later with `show`.
pub fn arrived(link: RexLink, cx: &mut App, show: fn(RexLink, &mut App)) -> Option<RexLink> {
    let now = cx.background_executor().now();
    let links = cx.default_global::<Links>();
    let before = links.last.replace(now);
    if before.is_none_or(|before| now - before >= FLOOD) {
        links.waiting = None;
        return Some(link);
    }
    if links.waiting.replace(link).is_none() {
        cx.spawn(async move |cx| {
            cx.background_executor().timer(EVERY).await;
            cx.update(|cx| {
                if let Some(link) = cx.default_global::<Links>().waiting.take() {
                    show(link, cx);
                }
            });
        })
        .detach();
    }
    None
}

/// A link that the server has not answered for yet.
pub(crate) struct Waiting {
    link: RexLink,
    /// Drops it in the end. `None` when it can be shown now.
    _end: Option<Task<()>>,
}

impl Workspace {
    /// Shows the place, as soon as the server has told what it has. A tab or a session is looked
    /// for on the host that the window shows.
    pub fn open_rex_link(&mut self, link: RexLink, window: &mut Window, cx: &mut Context<Self>) {
        if let RexLink::Settings(name) = &link {
            return self.open_settings(Route::named(name), window, cx);
        }
        let is_connected = self.core().read(cx).state().is_connected();
        let end = (!is_connected).then(|| Self::end_of_link(cx));
        self.linked = Some(Waiting { link, _end: end });
        self.follow_rex_link(window, cx);
    }

    fn end_of_link(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            // Both fail when the window has closed.
            cx.background_executor().timer(SILENCE).await;
            let _ = this.update(cx, |this, cx| {
                let notice = Notice::new(NoticeKind::Info, "The Link Waits for the Server");
                let notice = notice.detail("It is dropped if the server does not answer soon.");
                this.notify(notice.about(TOPIC), cx);
            });
            cx.background_executor().timer(PATIENCE).await;
            let _ = this.update(cx, |this, cx| {
                this.linked = None;
                let notice = Notice::new(NoticeKind::Warning, "The Link Was Dropped");
                let notice =
                    notice.detail("The server does not answer. Open the link again later.");
                this.notify(notice.about(TOPIC), cx);
            });
        })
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
        let Some(Waiting { link, .. }) = self.linked.take() else {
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
        self.notify(notice.about(TOPIC), cx);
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

    #[gpui::test]
    fn only_the_last_link_of_a_flood_is_shown(cx: &mut gpui::TestAppContext) {
        #[derive(Default)]
        struct Shown(Vec<String>);
        impl Global for Shown {}
        let arrive = |cx: &mut gpui::TestAppContext, name: &str| {
            let link = RexLink::read(&format!("rex://tab/{name}")).unwrap();
            let show = |link: RexLink, cx: &mut App| {
                cx.default_global::<Shown>().0.push(link.to_string());
            };
            cx.update(|cx| arrived(link, cx, show)).is_some()
        };
        let wait = |cx: &mut gpui::TestAppContext, milliseconds| {
            cx.executor()
                .advance_clock(Duration::from_millis(milliseconds));
            cx.run_until_parked();
        };
        assert!(arrive(cx, "first"));
        for name in ["1", "2", "3", "4", "5", "6"] {
            assert!(!arrive(cx, name), "the window stays where it is");
            wait(cx, 400);
        }
        wait(cx, 1000);
        let shown = cx.update(|cx| cx.default_global::<Shown>().0.clone());
        assert_eq!(shown, ["rex://tab/3", "rex://tab/6"]);
        wait(cx, 1000);
        assert!(arrive(cx, "later"));
    }
}
