//! The other way: programs of the server reach a port of this computer, as `ssh -R` does.

use super::{Tunnels, shared};
use crate::actions::Args;
use crate::failure;
use crate::files::Place;
use crate::hosts::{self, HostId};
use crate::palette::{Choice, Content, Then};
use crate::workspace::Workspace;
use dinorex_ui::picker::{Item, Page, Section};
use dinorex_ui::{Icon, Notice, NoticeKind};
use gpui::{App, Context, Window};
use rex_client::{Listen, Rex, Route, SessionId, Target, Tunnel, TunnelPhase};

/// A port of this computer that is open on a server.
pub struct SharedPort {
    pub id: usize,
    /// The one of the user's hosts that has it.
    pub server: HostId,
    pub port: u16,
    /// Dropping it closes the port.
    tunnel: Tunnel,
}

impl SharedPort {
    /// Where programs of the server find it. `None` while the server is not there: it gives
    /// another one when it starts again.
    pub fn address(&self) -> Option<String> {
        let state = self.tunnel.state();
        (state.phase == TunnelPhase::Open).then_some(state.address)
    }
}

impl Tunnels {
    /// Keeps the port open until someone closes it, and tells each address it has.
    fn add_shared(&mut self, server: HostId, port: u16, tunnel: Tunnel, cx: &mut Context<Self>) {
        self.count += 1;
        let id = self.count;
        let mut follower = tunnel.follow();
        let mut told = tunnel.state().address;
        let name = hosts::name_of(&server, cx);
        let tell = move |kind, what: &str, address: &str, cx: &mut App| {
            let notice = Notice::new(kind, format!("Port {port} {what} {name}"));
            let notice = notice.detail(address.to_owned());
            // The last news of a port takes the place of the one before.
            crate::shell::notify(notice.about(format!("shared-port-{id}")), cx);
        };
        tell(NoticeKind::Done, "Is Open on", &told, cx);
        self.shared.push(SharedPort {
            id,
            server,
            port,
            tunnel,
        });
        cx.notify();
        cx.spawn(async move |tunnels, cx| {
            while let Some(state) = follower.changed().await {
                if state.phase == TunnelPhase::Closed {
                    break;
                }
                let is_new = state.phase == TunnelPhase::Open && state.address != told;
                let follow = tunnels.update(cx, |_, cx| {
                    if is_new {
                        told = state.address;
                        tell(NoticeKind::Info, "Has a New Address on", &told, cx);
                    }
                    cx.notify();
                });
                if follow.is_err() {
                    return;
                }
            }
            let _ = tunnels.update(cx, |tunnels, cx| {
                // The user has not closed it: it would be gone from the list.
                if tunnels.shared.iter().any(|port| port.id == id) {
                    tell(NoticeKind::Warning, "Is No Longer Open on", &told, cx);
                    tunnels.close(id, cx);
                }
            });
        })
        .detach();
    }
}

pub fn shared_item(port: &SharedPort, id: String, title: String, cx: &App) -> Item {
    let address = port.address();
    let detail = address.unwrap_or("Waiting for the Server".to_owned());
    Item::new(id, title)
        .icon(Icon::Link)
        .detail(match hosts::name_among_others(&port.server, cx) {
            Some(host) => format!("{host} · {detail}"),
            None => detail,
        })
}

/// It is about the host that the window showed when it was opened, whatever comes after.
pub struct SharePage {
    server: HostId,
    rex: Rex,
    session: SessionId,
    typed: String,
}

pub fn share(w: &mut Workspace, _: &Args, window: &mut Window, cx: &mut Context<Workspace>) {
    if let Some(place) = Place::current(w, cx) {
        let tunnels = shared(cx).clone();
        w.follow_page(&tunnels, window, cx);
        let page = SharePage {
            server: w.host(cx).clone(),
            rex: w.core().read(cx).rex().clone(),
            session: place.session,
            typed: String::new(),
        };
        w.toggle_page(page, None, window, cx);
    }
}

impl SharePage {
    fn open(&self, port: u16, cx: &mut App) {
        // Another program of the server can have the same number.
        let listen = Listen::port(0);
        let target = Target::port(port);
        let route = Route::FromServer { listen, target };
        let tunnel = self.rex.open_tunnel(&self.session, route);
        let server = self.server.clone();
        cx.spawn(async move |cx| {
            let tunnel = tunnel.await;
            cx.update(|cx| match tunnel {
                Ok(tunnel) => {
                    let tunnels = shared(cx).clone();
                    tunnels.update(cx, |tunnels, cx| {
                        tunnels.add_shared(server, port, tunnel, cx)
                    });
                }
                Err(error) => failure::tell_copy("Port Not Shared", &error, cx),
            });
        })
        .detach();
    }

    /// The ports that this server has already.
    fn known<'a>(&self, cx: &'a App) -> Vec<&'a SharedPort> {
        let ports = shared(cx).read(cx).shared().iter();
        ports.filter(|port| port.server == self.server).collect()
    }
}

impl Content for SharePage {
    fn page(&self, _: &Workspace, cx: &App) -> Page {
        let open = self.known(cx);
        let name = hosts::name_of(&self.server, cx);
        let typed = self.typed.trim().parse::<u16>().ok();
        let typed = typed.filter(|port| *port > 0 && !open.iter().any(|open| open.port == *port));
        let typed = typed
            .map(|port| Item::new(port.to_string(), format!("Share Port {port}")).icon(Icon::Plug));
        let open = open.iter().map(|open| {
            let title = format!("Close Port {}", open.port);
            shared_item(open, open.port.to_string(), title, cx)
        });
        let sections = vec![
            Section::new(typed.into_iter().collect()),
            Section::titled(format!("Open on {name}"), open.collect()),
        ];
        let mut page = Page::new("share-port", "Port of this computer…", sections)
            .titled(format!("Share Port with {name}"));
        page.empty = Some("Type a port, such as 5173.".into());
        page
    }

    fn typed(&mut self, text: &str, _: &mut Workspace, _: &mut Context<Workspace>) {
        self.typed = text.to_owned();
    }

    fn choose(&mut self, choice: Choice, _: &mut Workspace, cx: &mut Context<Workspace>) -> Then {
        let Choice::Item(item) = choice else {
            return Then::Stay;
        };
        let Ok(port) = item.parse::<u16>() else {
            return Then::Stay;
        };
        let open = self.known(cx).into_iter().find(|open| open.port == port);
        if let Some(id) = open.map(|open| open.id) {
            let tunnels = shared(cx).clone();
            tunnels.update(cx, |tunnels, cx| tunnels.close(id, cx));
            return Then::Stay;
        }
        self.open(port, cx);
        Then::close()
    }
}
