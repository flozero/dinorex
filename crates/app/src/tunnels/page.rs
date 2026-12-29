//! Forward Port and Close Port Forward.

use super::address::Address;
use super::share::shared_item;
use super::{After, Forward, shared};
use crate::files::Place;
use crate::hosts;
use crate::palette::{Choice, Content, Then};
use crate::workspace::Workspace;
use dinorex_ui::Icon;
use dinorex_ui::picker::{Item, Page, Section};
use gpui::{App, AppContext, Context, Entity, Window};
use rex_client::TERMINAL_CREATOR;
use serde::Deserialize;
use serde_json::json;

const OPEN: &str = "open:";
const CLOSE: &str = "close";
const CLOSE_ALL: &str = "close-all";

pub struct ForwardPage {
    /// Where new ones go through. Without it, the page only closes.
    place: Option<Place>,
    listening: Entity<Listening>,
    typed: String,
}

/// The ports that programs of the session listen on.
#[derive(Default)]
struct Listening(Vec<u16>);

#[derive(Deserialize)]
struct Ports {
    #[serde(default)]
    ports: Vec<Port>,
}

#[derive(Deserialize)]
struct Port {
    port: u16,
}

impl ForwardPage {
    pub fn to_open(w: &Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let place = Place::current(w, cx);
        let page = Self::new(place, w, window, cx);
        if let Some(place) = &page.place {
            page.listening
                .update(cx, |listening, cx| listening.ask(place, w, cx));
        }
        page
    }

    pub fn to_close(w: &Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        Self::new(None, w, window, cx)
    }

    fn new(
        place: Option<Place>,
        w: &Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let listening = cx.new(|_| Listening::default());
        w.follow_page(&listening, window, cx);
        let tunnels = shared(cx).clone();
        w.follow_page(&tunnels, window, cx);
        Self {
            place,
            listening,
            typed: String::new(),
        }
    }
}

impl Listening {
    fn ask(&mut self, place: &Place, w: &Workspace, cx: &mut Context<Self>) {
        let core = w.core().read(cx);
        let Some(session) = core.state().session(&place.session) else {
            return;
        };
        let blocks = session.windows.iter().flat_map(|tab| tab.blocks());
        let terminals = blocks.filter(|block| block.creator == TERMINAL_CREATOR);
        let rex = core.rex();
        let answers: Vec<_> = terminals
            .map(|block| rex.call_block(&place.session, &block.id, "ports", json!({})))
            .collect();
        for answer in answers {
            cx.spawn(async move |listening, cx| {
                let Ok(answer) = answer.await else {
                    return;
                };
                let Ok(Ports { ports }) = serde_json::from_value(answer) else {
                    return;
                };
                let _ = listening.update(cx, |listening, cx| {
                    listening.0.extend(ports.iter().map(|port| port.port));
                    listening.0.sort_unstable();
                    listening.0.dedup();
                    cx.notify();
                });
            })
            .detach();
        }
    }
}

fn open_item(forward: &Forward, cx: &App) -> Item {
    let title = match forward.host.as_str() {
        "localhost" => format!("Port {}", forward.port),
        host => format!("{host}:{}", forward.port),
    };
    let detail = match (forward.is_waiting(), forward.local_port()) {
        (false, Some(port)) => format!("localhost:{port}"),
        _ => "Waiting for the Server".to_owned(),
    };
    Item::new(format!("{OPEN}{}", forward.id), title)
        .icon(Icon::Link)
        .detail(match hosts::name_among_others(&forward.server, cx) {
            Some(host) => format!("{host} · {detail}"),
            None => detail,
        })
}

impl Content for ForwardPage {
    fn page(&self, w: &Workspace, cx: &App) -> Page {
        let tunnels = shared(cx).read(cx);
        let closes = self.place.is_none();
        // A port is opened on the host of the window, and closed on any one.
        let open = tunnels.open().iter();
        let open = open.filter(|forward| closes || forward.server == *w.host(cx));
        let open: Vec<_> = open.collect();
        let items = open.iter().map(|forward| open_item(forward, cx));
        let mut sections = vec![Section::titled("Open Here", items.collect())];
        if closes {
            let others = tunnels.shared().iter();
            let others = others.map(|port| {
                let title = format!("Port {}", port.port);
                shared_item(port, format!("{OPEN}{}", port.id), title, cx)
            });
            sections.push(Section::titled("Open on the Server", others.collect()));
            if open.len() + tunnels.shared().len() > 1 {
                let all = Item::new(CLOSE_ALL, "Close All Port Forwards").icon(Icon::Close);
                sections.push(Section::new(vec![all]));
            }
            let mut page = Page::new("close-port", "Search ports…", sections)
                .titled("Close Port Forward")
                .enter("Close");
            page.empty = Some("No port is forwarded.".into());
            return page;
        }
        let is_known = |port: u16| {
            let is_same = |forward: &&Forward| forward.host == "localhost" && forward.port == port;
            open.iter().any(is_same)
        };
        let ports = self.listening.read(cx).0.iter();
        let ports = ports.filter(|port| !is_known(**port));
        let ports = ports.map(|port| {
            Item::new(port.to_string(), format!("Port {port}"))
                .icon(Icon::Plug)
                .detail("Used in This Session")
        });
        sections.push(Section::titled("On the Server", ports.collect()));
        let typed = Address::parse(&self.typed)
            .filter(|address| address.host != "localhost" || !is_known(address.port));
        if typed.is_some() {
            let typed = self.typed.trim().to_owned();
            let title = format!("Forward {typed}");
            sections.insert(
                0,
                Section::new(vec![Item::new(typed, title).icon(Icon::Plug)]),
            );
        }
        let mut page = Page::new("forward-port", "Port, host:port, or address…", sections)
            .titled("Forward Port")
            .action(CLOSE, "Close", "alt-enter")
            .enter("Open");
        page.empty = Some("Type a port, such as 5173.".into());
        page
    }

    fn typed(&mut self, text: &str, _: &mut Workspace, _: &mut Context<Workspace>) {
        self.typed = text.to_owned();
    }

    fn choose(&mut self, choice: Choice, _: &mut Workspace, cx: &mut Context<Workspace>) -> Then {
        let (item, closes) = match choice {
            Choice::Item(item) => (item, self.place.is_none()),
            Choice::Action { item, .. } => (item, true),
            Choice::Items(_) | Choice::Text(_) => return Then::Stay,
        };
        let id = item
            .strip_prefix(OPEN)
            .and_then(|id| id.parse::<usize>().ok());
        let tunnels = shared(cx).clone();
        if closes {
            if item == CLOSE_ALL {
                tunnels.update(cx, |tunnels, cx| tunnels.close_all(cx));
            }
            if let Some(id) = id {
                tunnels.update(cx, |tunnels, cx| tunnels.close(id, cx));
            }
            return Then::Stay;
        }
        let forward = id.and_then(|id| {
            let mut open = tunnels.read(cx).open().iter();
            open.find(|forward| forward.id == id).map(Forward::address)
        });
        let after = match forward {
            Some(_) => After::OpenBrowser,
            None => After::Tell,
        };
        let address = forward.or_else(|| Address::parse(&item));
        let (Some(place), Some(address)) = (self.place.clone(), address) else {
            return Then::Stay;
        };
        Then::act(move |w, _, cx| w.forward(&place.session, address, after, cx))
    }
}
