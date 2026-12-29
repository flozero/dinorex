//! The other way: programs of the server reach a port of this computer, as `ssh -R` does.

use super::{Tunnels, shared};
use crate::actions::Args;
use crate::failure;
use crate::files::Place;
use crate::palette::{Choice, Content, Then};
use crate::workspace::Workspace;
use dinorex_ui::picker::{Item, Page, Section};
use dinorex_ui::{Icon, Notice, NoticeKind};
use gpui::{App, Context, Window};
use rex_client::{Listen, Route, SessionId, Target, Tunnel, TunnelPhase};

/// A port of this computer that is open on the server.
pub struct SharedPort {
    pub id: usize,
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
    fn add_shared(&mut self, port: u16, tunnel: Tunnel, cx: &mut Context<Self>) {
        self.count += 1;
        let id = self.count;
        let mut follower = tunnel.follow();
        let mut told = tunnel.state().address;
        tell(NoticeKind::Done, port, "Is Open on the Server", &told, cx);
        self.shared.push(SharedPort { id, port, tunnel });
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
                        let what = "Has a New Address on the Server";
                        tell(NoticeKind::Info, port, what, &told, cx);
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
                    let what = "Is No Longer Open on the Server";
                    tell(NoticeKind::Warning, port, what, &told, cx);
                    tunnels.close(id, cx);
                }
            });
        })
        .detach();
    }
}

/// The last news of a port takes the place of the one before.
fn tell(kind: NoticeKind, port: u16, what: &str, address: &str, cx: &mut App) {
    let notice = Notice::new(kind, format!("Port {port} {what}")).detail(address.to_owned());
    crate::shell::notify(notice.about(format!("shared-port-{port}")), cx);
}

pub fn shared_item(port: &SharedPort, id: String, title: String) -> Item {
    let detail = port
        .address()
        .unwrap_or("Waiting for the Server".to_owned());
    Item::new(id, title).icon(Icon::Link).detail(detail)
}

pub struct SharePage {
    session: SessionId,
    typed: String,
}

pub fn share(w: &mut Workspace, _: &Args, window: &mut Window, cx: &mut Context<Workspace>) {
    if let Some(place) = Place::current(w, cx) {
        let tunnels = shared(cx).clone();
        w.follow_page(&tunnels, window, cx);
        let page = SharePage {
            session: place.session,
            typed: String::new(),
        };
        w.toggle_page(page, None, window, cx);
    }
}

fn open_port(port: u16, session: &SessionId, w: &Workspace, cx: &mut Context<Workspace>) {
    // Another program of the server can have the same number.
    let listen = Listen::port(0);
    let target = Target::port(port);
    let rex = w.core().read(cx).rex();
    let tunnel = rex.open_tunnel(session, Route::FromServer { listen, target });
    cx.spawn(async move |_, cx| {
        let tunnel = tunnel.await;
        cx.update(|cx| match tunnel {
            Ok(tunnel) => {
                let tunnels = shared(cx).clone();
                tunnels.update(cx, |tunnels, cx| tunnels.add_shared(port, tunnel, cx));
            }
            Err(error) => failure::tell_copy("Port Not Shared", &error, cx),
        });
    })
    .detach();
}

impl Content for SharePage {
    fn page(&self, _: &Workspace, cx: &App) -> Page {
        let open = shared(cx).read(cx).shared();
        let typed = self.typed.trim().parse::<u16>().ok();
        let typed = typed.filter(|port| *port > 0 && !open.iter().any(|open| open.port == *port));
        let typed = typed
            .map(|port| Item::new(port.to_string(), format!("Share Port {port}")).icon(Icon::Plug));
        let open = open.iter().map(|open| {
            let title = format!("Close Port {}", open.port);
            shared_item(open, open.port.to_string(), title)
        });
        let sections = vec![
            Section::new(typed.into_iter().collect()),
            Section::titled("Open on the Server", open.collect()),
        ];
        let mut page = Page::new("share-port", "Port of this computer…", sections)
            .titled("Share Port with Server");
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
        let tunnels = shared(cx).clone();
        let mut open = tunnels.read(cx).shared().iter();
        if let Some(open) = open.find(|open| open.port == port).map(|open| open.id) {
            tunnels.update(cx, |tunnels, cx| tunnels.close(open, cx));
            return Then::Stay;
        }
        let session = self.session.clone();
        Then::act(move |w, _, cx| open_port(port, &session, w, cx))
    }
}
