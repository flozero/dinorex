//! The other way: programs of the server reach a port of this computer, as `ssh -R` does.

use crate::actions::Args;
use crate::failure;
use crate::files::Place;
use crate::palette::{Choice, Content, Then};
use crate::workspace::Workspace;
use dinorex_ui::picker::{Item, Page, Section};
use dinorex_ui::{Icon, Notice, NoticeKind};
use gpui::{App, Context, Global, Window};
use rex_client::{Listen, Route, SessionId, Target, Tunnel, TunnelPhase};

/// The ports that are open on the server. Dropping a tunnel closes its port.
#[derive(Default)]
struct SharedPorts(Vec<(u16, Tunnel)>);

impl Global for SharedPorts {}

pub struct SharePage {
    session: SessionId,
    typed: String,
}

pub fn share(w: &mut Workspace, _: &Args, window: &mut Window, cx: &mut Context<Workspace>) {
    if let Some(place) = Place::current(w, cx) {
        let page = SharePage {
            session: place.session,
            typed: String::new(),
        };
        w.toggle_page(page, None, window, cx);
    }
}

/// The address on the server, for each port that is still open.
pub fn shared_ports(cx: &App) -> Vec<(u16, String)> {
    let ports = cx.try_global::<SharedPorts>();
    let ports = ports.into_iter().flat_map(|ports| &ports.0);
    let open = ports.map(|(port, tunnel)| (*port, tunnel.state()));
    let open = open.filter(|(_, state)| state.phase != TunnelPhase::Closed);
    open.map(|(port, state)| (port, state.address)).collect()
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
                let title = format!("Port {port} Is Open on the Server");
                let address = tunnel.state().address;
                let notice = Notice::new(NoticeKind::Done, title).detail(address);
                cx.default_global::<SharedPorts>().0.push((port, tunnel));
                crate::shell::notify(notice.about("tunnels"), cx);
            }
            Err(error) => failure::tell_copy("Port Not Shared", &error, cx),
        });
    })
    .detach();
}

impl Content for SharePage {
    fn page(&self, _: &Workspace, cx: &App) -> Page {
        let open = shared_ports(cx);
        let typed = self.typed.trim().parse::<u16>().ok();
        let typed = typed.filter(|port| *port > 0 && !open.iter().any(|(open, _)| open == port));
        let typed = typed
            .map(|port| Item::new(port.to_string(), format!("Share Port {port}")).icon(Icon::Plug));
        let open = open.into_iter().map(|(port, address)| {
            Item::new(port.to_string(), format!("Close Port {port}"))
                .icon(Icon::Link)
                .detail(address)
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
        if shared_ports(cx).iter().any(|(open, _)| *open == port) {
            let ports = &mut cx.default_global::<SharedPorts>().0;
            ports.retain(|(open, _)| *open != port);
            cx.notify();
            return Then::Stay;
        }
        let session = self.session.clone();
        Then::act(move |w, _, cx| open_port(port, &session, w, cx))
    }
}
