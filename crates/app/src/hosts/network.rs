//! The network of this computer comes back, or is another one: the hosts that do not answer are
//! tried at once. The kernel tells it, whatever manages the network.

use super::{Hosts, shared};
use futures::StreamExt;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use gpui::{App, Context};
use rex_client::ConnectionState;
use rustix::io::{Errno, Result};
use rustix::net::netlink::SocketAddrNetlink;
use rustix::net::{AddressFamily, RecvFlags, SocketFlags, SocketType, bind, recv, socket_with};
use std::thread;
use std::time::Duration;

/// An address is there or gone, for IPv4 (0x10) and IPv6 (0x100). See `man 7 rtnetlink`.
const ADDRESSES: u32 = 0x10 | 0x100;
/// Several changes come together. Names and routes are there a little after the address.
const SETTLED: Duration = Duration::from_secs(1);

/// Says each change of the addresses of this computer, from a thread of its own.
fn changes() -> Result<UnboundedReceiver<()>> {
    let (family, kind) = (AddressFamily::NETLINK, SocketType::RAW);
    let socket = socket_with(family, kind, SocketFlags::CLOEXEC, None)?;
    bind(&socket, &SocketAddrNetlink::new(0, ADDRESSES))?;
    let (sender, receiver) = unbounded();
    thread::spawn(move || {
        // What the message says does not count.
        let mut message = [0; 1024];
        loop {
            match recv(&socket, &mut message, RecvFlags::empty()) {
                // Too many at once: some are lost, and there was a change.
                Ok(_) | Err(Errno::NOBUFS) => {}
                Err(Errno::INTR) => continue,
                Err(_) => return,
            }
            if sender.unbounded_send(()).is_err() {
                return;
            }
        }
    });
    Ok(receiver)
}

/// Without news of the network, the hosts are only tried from time to time.
pub fn follow(cx: &mut App) {
    let mut changes = match changes() {
        Ok(changes) => changes,
        Err(error) => return eprintln!("dinorex: no news of the network: {error}"),
    };
    let hosts = shared(cx).clone();
    cx.spawn(async move |cx| {
        while changes.next().await.is_some() {
            cx.background_executor().timer(SETTLED).await;
            while changes.try_recv().is_ok() {}
            hosts.update(cx, |hosts, cx| hosts.try_again(cx));
        }
    })
    .detach();
}

impl Hosts {
    /// Tries the hosts that wait for their next attempt. The ones that wait for the user go on
    /// waiting.
    pub(crate) fn try_again(&self, cx: &mut Context<Self>) {
        for core in self.list.iter().filter_map(|host| host.core.as_ref()) {
            let core = core.read(cx);
            if let ConnectionState::Reconnecting { .. } = core.state().connection {
                core.rex().retry_now();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    const INSIDE: &str = "DINOREX_TEST_NETWORK";

    /// It runs again in a network of its own, where it can change the addresses.
    #[test]
    #[ignore = "needs user namespaces"]
    fn a_new_address_is_told() {
        if std::env::var_os(INSIDE).is_none() {
            let done = Command::new("unshare")
                .args(["--user", "--map-root-user", "--net"])
                .arg(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "hosts::network::tests::a_new_address_is_told",
                ])
                .env(INSIDE, "1")
                .output()
                .unwrap();
            assert!(done.status.success(), "{done:?}");
            return;
        }
        let mut changes = changes().unwrap();
        thread::sleep(Duration::from_millis(100));
        assert!(changes.try_recv().is_err(), "nothing has changed yet");
        let up = Command::new("ip")
            .args(["link", "set", "lo", "up"])
            .status();
        assert!(up.unwrap().success());
        assert_eq!(futures::executor::block_on(changes.next()), Some(()));
    }
}
