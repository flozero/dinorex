//! Servers that listen on a port.

use std::net::TcpListener;
use std::time::{Duration, Instant};

use rex_client::*;

use crate::client::Client;
use crate::server::Server;

fn options(address: &str) -> Options {
    Options {
        address: Address::read(address).unwrap(),
        same_computer: false,
        ..Options::default()
    }
}

/// A server that also listens on a port of this computer. Returns the port.
fn with_port() -> (Server, u16) {
    let free = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    let listen = format!("http://127.0.0.1:{port}").leak();
    let options = vec!["--allow-anonymous", "--extra-listen", listen];
    (Server::with(options.leak()), port)
}

#[test]
#[ignore = "needs rex"]
fn a_terminal_goes_through_http() {
    let (_server, port) = with_port();
    // HTTPS first: this port does not speak it.
    let client = Client::start(options(&format!("127.0.0.1:{port}")));
    client.wait("the connection", State::is_connected);
    let (session, block) = client.session("web", &BlockSpec::command(&["cat"]));
    let mut terminal = client.rex.open_terminal(&session, &block).unwrap();
    assert!(terminal.blocking_recv().is_some());
}

#[test]
#[ignore = "needs rex"]
fn https_is_never_given_up() {
    let (_server, port) = with_port();
    let client = Client::start(options(&format!("https://127.0.0.1:{port}")));
    client.wait("the failure", |state| {
        matches!(&state.connection, ConnectionState::Reconnecting { attempt: 2.., error }
            if *error == Error::NotSecure)
    });
}

#[test]
#[ignore = "needs rex"]
fn a_silent_host_does_not_slow_the_others() {
    let (_server, port) = with_port();
    // It takes the connection and never says a word.
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let silent_port = silent.local_addr().unwrap().port();
    let start = Instant::now();
    let stalled = Client::start(options(&format!("http://127.0.0.1:{silent_port}")));
    let good = Client::start(options(&format!("http://127.0.0.1:{port}")));
    good.wait("the connection", State::is_connected);
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_eq!(stalled.rex.state().connection, ConnectionState::Connecting);
    stalled.rex.close();
    assert!(start.elapsed() < Duration::from_secs(6));
}
