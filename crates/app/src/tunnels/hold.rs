//! `localhost` is two addresses: a tunnel listens on `127.0.0.1`, and browsers try `[::1]` too.
//! Another program there would get what is meant for the server.

use rustix::fd::OwnedFd;
use rustix::io::Errno;
use rustix::net::{AddressFamily, SocketFlags, SocketType, bind, socket_with};
use std::net::{Ipv6Addr, SocketAddrV6};

/// Takes `[::1]` at this port and never listens: who tries it is refused, and goes on to the
/// tunnel.
pub struct Held {
    /// `None` when this computer has no IPv6: there is nothing to take then.
    _socket: Option<OwnedFd>,
}

/// `None` when another program has it.
pub fn hold(port: u16) -> Option<Held> {
    let take = || {
        let (kind, flags) = (SocketType::STREAM, SocketFlags::CLOEXEC);
        let socket = socket_with(AddressFamily::INET6, kind, flags, None)?;
        bind(&socket, &SocketAddrV6::new(Ipv6Addr::LOCALHOST, port, 0, 0))?;
        Ok(socket)
    };
    match take() {
        Err(Errno::ADDRINUSE) => None,
        socket => Some(Held {
            _socket: socket.ok(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};

    #[test]
    fn a_port_is_held_until_it_is_dropped() {
        // Another test may take a port as soon as it is free.
        let (port, held) = (0..20)
            .find_map(|_| {
                let listener = TcpListener::bind("[::1]:0").unwrap();
                let port = listener.local_addr().unwrap().port();
                assert!(hold(port).is_none());
                drop(listener);
                hold(port).map(|held| (port, held))
            })
            .unwrap();
        assert!(TcpListener::bind(("::1", port)).is_err());
        assert!(TcpStream::connect(("::1", port)).is_err());
        drop(held);
        assert!(TcpListener::bind(("::1", port)).is_ok());
    }
}
