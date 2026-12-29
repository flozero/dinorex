//! Servers that listen on a port.

use std::io::copy;
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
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

/// Another port that leads to this one, and what can cut its connections.
fn relay(port: u16) -> (u16, Arc<Mutex<Vec<TcpStream>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let own = listener.local_addr().unwrap().port();
    let streams = Arc::new(Mutex::new(Vec::new()));
    let open = streams.clone();
    std::thread::spawn(move || {
        for client in listener.incoming() {
            let client = client.unwrap();
            let server = TcpStream::connect(("127.0.0.1", port)).unwrap();
            for (from, to) in [(&client, &server), (&server, &client)] {
                let (mut from, mut to) = (from.try_clone().unwrap(), to.try_clone().unwrap());
                std::thread::spawn(move || copy(&mut from, &mut to));
            }
            open.lock().unwrap().extend([client, server]);
        }
    });
    (own, streams)
}

#[test]
#[ignore = "needs rex"]
fn after_a_cut_plain_http_starts_anew() {
    let (_server, port) = with_port();
    let (port, streams) = relay(port);
    let client = Client::start(options(&format!("http://127.0.0.1:{port}")));
    client.wait("the connection", State::is_connected);
    let id = |state: &State| state.server.as_ref().map(|server| server.client_id.clone());
    let before = id(&client.rex.state());
    let (session, block) = client.session("web", &BlockSpec::command(&["cat"]));
    client
        .rex
        .own_blocks(&session, std::slice::from_ref(&block))
        .unwrap();
    client.wait("our block", |state| state.owns(&block));
    for stream in streams.lock().unwrap().drain(..) {
        let _ = stream.shutdown(Shutdown::Both);
    }
    client.wait("the loss", |state| !state.is_connected());
    client.wait("the connection", State::is_connected);
    // The token of the client before was not sent: another computer could have read it.
    assert_ne!(id(&client.rex.state()), before);
    client.wait("our block again", |state| state.owns(&block));
}
