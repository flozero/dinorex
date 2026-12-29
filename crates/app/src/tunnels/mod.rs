//! Ports of the server that programs of this computer reach, as `ssh -L` does. They close with
//! the app.

mod address;
mod hold;
mod page;

use crate::actions::Args;
use crate::core::Core;
use crate::failure;
use crate::files::Place;
use crate::hosts::HostId;
use crate::rex_link::RexLink;
use crate::workspace::Workspace;
use address::Address;
use dinorex_ui::{Notice, NoticeKind};
use gpui::{App, AppContext, ClipboardItem, Context, Entity, Global, Window};
use hold::{Held, hold};
use page::ForwardPage;
use rex_client::{Error, Listen, Rex, Route, SessionId, Target, Tunnel, TunnelPhase};

/// A port of the server that is open here.
pub struct Forward {
    pub id: usize,
    /// The one of the user's hosts that has it.
    pub server: HostId,
    pub host: String,
    pub port: u16,
    /// Dropping it closes the port.
    tunnel: Tunnel,
    _held: Held,
}

/// The port on this computer.
fn local_port(tunnel: &Tunnel) -> Option<u16> {
    let address = tunnel.state().address;
    address.rsplit(':').next()?.parse().ok()
}

impl Forward {
    pub fn local_port(&self) -> Option<u16> {
        local_port(&self.tunnel)
    }

    /// The server is not there for now.
    pub fn is_waiting(&self) -> bool {
        self.tunnel.state().phase == TunnelPhase::Waiting
    }

    fn address(&self) -> Address {
        Address::of_port(&self.host, self.port)
    }
}

#[derive(Default)]
pub struct Tunnels {
    open: Vec<Forward>,
    count: usize,
}

struct Shared(Entity<Tunnels>);

impl Global for Shared {}

pub fn init(cx: &mut App) {
    let tunnels = cx.new(|_| Tunnels::default());
    cx.set_global(Shared(tunnels));
}

pub fn shared(cx: &App) -> &Entity<Tunnels> {
    &cx.global::<Shared>().0
}

impl Tunnels {
    pub fn open(&self) -> &[Forward] {
        &self.open
    }

    fn find(&self, server: &HostId, address: &Address) -> Option<&Forward> {
        let mut open = self.open.iter().filter(|forward| forward.server == *server);
        open.find(|forward| forward.host == address.host && forward.port == address.port)
    }

    fn close_all(&mut self, cx: &mut Context<Self>) {
        self.open.clear();
        cx.notify();
    }

    fn close(&mut self, id: usize, cx: &mut Context<Self>) {
        self.open.retain(|forward| forward.id != id);
        cx.notify();
    }

    /// Keeps the port open, until someone closes it.
    fn add(
        &mut self,
        server: &HostId,
        address: &Address,
        (tunnel, held): (Tunnel, Held),
        cx: &mut Context<Self>,
    ) {
        self.count += 1;
        let id = self.count;
        let mut follower = tunnel.follow();
        self.open.push(Forward {
            id,
            server: server.clone(),
            host: address.host.clone(),
            port: address.port,
            tunnel,
            _held: held,
        });
        cx.notify();
        cx.spawn(async move |tunnels, cx| {
            while let Some(state) = follower.changed().await {
                if state.phase == TunnelPhase::Closed {
                    break;
                }
                if tunnels.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
            let _ = tunnels.update(cx, |tunnels, cx| tunnels.close(id, cx));
        })
        .detach();
    }
}

pub fn same_computer(_: &Args, w: &Workspace, cx: &App) -> Option<&'static str> {
    let is_here = Place::current(w, cx)?.is_here(w, cx);
    is_here.then_some("The ports of this server are on this computer already.")
}

pub fn none_open(_: &Args, _: &Workspace, cx: &App) -> Option<&'static str> {
    let is_empty = shared(cx).read(cx).open.is_empty();
    is_empty.then_some("No port is forwarded.")
}

pub fn forward(w: &mut Workspace, _: &Args, window: &mut Window, cx: &mut Context<Workspace>) {
    let page = ForwardPage::to_open(w, window, cx);
    w.toggle_page(page, None, window, cx);
}

pub fn close(w: &mut Workspace, _: &Args, window: &mut Window, cx: &mut Context<Workspace>) {
    let page = ForwardPage::to_close(w, window, cx);
    w.toggle_page(page, None, window, cx);
}

/// The same number here is the simplest. Another program can have it: then any free one does.
fn any_port(address: &Address) -> [u16; 4] {
    [address.port, 0, 0, 0]
}

/// Opens the first of these ports that is free here. 0 is any one.
async fn open_tunnel(
    rex: &Rex,
    session: &SessionId,
    address: &Address,
    ports: &[u16],
) -> Result<(Tunnel, Held), Error> {
    let mut why = Error::Unable("the port is not free on this computer".into());
    for &port in ports {
        let target = Target::Port {
            host: address.host.clone(),
            port: address.port,
        };
        let listen = Listen::port(port);
        let route = Route::ToServer { listen, target };
        match rex.open_tunnel(session, route).await {
            Ok(tunnel) => {
                if let Some(held) = local_port(&tunnel).and_then(hold) {
                    return Ok((tunnel, held));
                }
            }
            Err(error) => why = error,
        }
    }
    Err(why)
}

#[derive(Clone, Copy, PartialEq)]
enum After {
    /// Only says that the port is open.
    Tell,
    OpenBrowser,
}

impl Workspace {
    /// Opens a web or mail address with the app of the desktop. One of the server itself means
    /// nothing on another computer: its port is forwarded first.
    pub fn open_address(&mut self, place: &Place, address: &str, cx: &mut Context<Self>) {
        if RexLink::is_one(address) {
            return self.open_rex_text(address, cx);
        }
        let of_server = Address::of_loopback(address).filter(|_| !place.is_here(self, cx));
        match of_server {
            Some(address) => self.forward(&place.session, address, After::OpenBrowser, cx),
            None => cx.open_url(address),
        }
    }

    fn forward(
        &mut self,
        session: &SessionId,
        address: Address,
        after: After,
        cx: &mut Context<Self>,
    ) {
        let server = self.host(cx).clone();
        let known = shared(cx).read(cx).find(&server, &address);
        if let Some(port) = known.and_then(Forward::local_port) {
            return tell_open(&address, port, after, cx);
        }
        let rex = self.core().read(cx).rex().clone();
        let session = session.clone();
        cx.spawn(async move |_, cx| {
            let tunnel = open_tunnel(&rex, &session, &address, &any_port(&address)).await;
            cx.update(|cx| {
                let tunnel = match tunnel {
                    Ok(tunnel) => tunnel,
                    Err(error) => return failure::tell_copy("Port Not Forwarded", &error, cx),
                };
                let tunnels = shared(cx).clone();
                let port = tunnels.update(cx, |tunnels, cx| {
                    tunnels.add(&server, &address, tunnel, cx);
                    tunnels.open.last().and_then(Forward::local_port)
                });
                if let Some(port) = port {
                    tell_open(&address, port, after, cx);
                }
            });
        })
        .detach();
    }
}

/// Opens the page of a sign-in that comes back to a port of the server: the browser is on this
/// computer, so the port must be open here first, with the same number.
pub fn sign_in(core: &Entity<Core>, session: SessionId, port: u16, link: String, cx: &mut App) {
    let server = core.read(cx).host().clone();
    let address = Address::of_port("localhost", port);
    let known = shared(cx).read(cx).find(&server, &address);
    if known.and_then(Forward::local_port) == Some(port) {
        return cx.open_url(&link);
    }
    let rex = core.read(cx).rex().clone();
    cx.spawn(async move |cx| {
        let tunnel = open_tunnel(&rex, &session, &address, &[port]).await;
        cx.update(|cx| match tunnel {
            Ok(tunnel) => {
                let tunnels = shared(cx).clone();
                tunnels.update(cx, |tunnels, cx| tunnels.add(&server, &address, tunnel, cx));
                cx.open_url(&link);
            }
            Err(error) => failure::tell_copy("The Sign-In Cannot Come Back", &error, cx),
        });
    })
    .detach();
}

fn tell_open(address: &Address, port: u16, after: After, cx: &mut App) {
    let link = address.link(port);
    let title = format!("Port {} Is Open Here", address.port);
    let copied = link.clone();
    let mut notice = Notice::new(NoticeKind::Done, title)
        .detail(link.clone())
        .about("tunnels")
        .button("Copy Link", move |_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()))
        });
    match after {
        After::OpenBrowser => cx.open_url(&link),
        After::Tell => {
            notice = notice.button("Open", move |_, cx| cx.open_url(&link));
        }
    }
    crate::shell::notify(notice, cx);
}
