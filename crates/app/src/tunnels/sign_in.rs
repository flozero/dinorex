//! The port that a sign-in of a remote host comes back to. The host has chosen it, so it does not
//! stay open.

use super::{Address, Forward, Tunnels, open_tunnel, shared};
use crate::core::Core;
use crate::failure;
use gpui::{App, Context, Entity, FutureExt, Task};
use rex_client::{SessionId, TunnelFollower, TunnelState};
use std::time::Duration;

/// The longest that the port is open.
pub const LONGEST: Duration = Duration::from_secs(10 * 60);
/// The browser has come back: it may load a last page.
const LAST_PAGE: Duration = Duration::from_secs(30);

/// Opens the page of a sign-in that comes back to a port of the server: the browser is on this
/// computer, so the port must be open here first, with the same number.
pub fn sign_in(core: &Entity<Core>, session: SessionId, port: u16, link: String, cx: &mut App) {
    let server = core.read(cx).host().clone();
    let address = Address::of_port("localhost", port);
    let tunnels = shared(cx).clone();
    let known = tunnels.read(cx).find(&server, &address);
    if let Some(known) = known.filter(|known| known.local_port() == Some(port)) {
        if known.end.is_some() {
            let id = known.id;
            tunnels.update(cx, |tunnels, cx| tunnels.end_with_sign_in(id, cx));
        }
        return cx.open_url(&link);
    }
    let rex = core.read(cx).rex().clone();
    cx.spawn(async move |cx| {
        let tunnel = open_tunnel(&rex, &session, &address, &[port]).await;
        cx.update(|cx| match tunnel {
            Ok(tunnel) => {
                tunnels.update(cx, |tunnels, cx| {
                    let id = tunnels.add(&server, &address, tunnel, cx);
                    tunnels.end_with_sign_in(id, cx);
                });
                cx.open_url(&link);
            }
            Err(error) => failure::tell_copy("The Sign-In Cannot Come Back", &error, cx),
        });
    })
    .detach();
}

impl Tunnels {
    fn end_with_sign_in(&mut self, id: usize, cx: &mut Context<Self>) {
        let mut open = self.open.iter_mut();
        if let Some(forward) = open.find(|forward| forward.id == id) {
            forward.end = Some(end(forward, cx));
        }
    }
}

fn end(forward: &Forward, cx: &mut Context<Tunnels>) -> Task<()> {
    let (id, state, follower) = (forward.id, forward.tunnel.state(), forward.tunnel.follow());
    cx.spawn(async move |tunnels, cx| {
        let executor = cx.background_executor().clone();
        let done = async {
            come_back(state, follower).await;
            executor.timer(LAST_PAGE).await;
        };
        // The time is over, or the user is back: the same end.
        let _ = done.with_timeout(LONGEST, &executor).await;
        let _ = tunnels.update(cx, |tunnels, cx| tunnels.close(id, cx));
    })
}

/// Waits for the first connection.
async fn come_back(mut before: TunnelState, mut follower: TunnelFollower) {
    while let Some(state) = follower.changed().await {
        // A quick one is over already, and has left its error. A change of the phase is
        // about the server.
        if state.connections > 0 || (state.phase == before.phase && state != before) {
            return;
        }
        before = state;
    }
}
