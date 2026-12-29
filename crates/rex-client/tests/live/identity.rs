//! A server that must be the one that the app knows.

use std::os::unix::fs::symlink;

use rex_client::*;

use crate::client::*;
use crate::server::Server;

/// Waits for the client to refuse the server. Returns the id that the server gave.
fn refused(client: &Client) -> String {
    let other = |state: &State| match &state.connection {
        ConnectionState::Failed(Error::OtherServer { host_id }) => Some(host_id.clone()),
        _ => None,
    };
    client.wait("the refusal", |state| other(state).is_some());
    other(&client.rex.state()).unwrap()
}

#[test]
#[ignore = "needs the rex command"]
fn another_server_at_the_address_waits_for_the_user() {
    let (mut known, other) = (Server::start(), Server::start());
    let address = known.folder.join("address");
    symlink(known.socket(), &address).unwrap();
    let client = Client::start(Options {
        address: address.clone().into(),
        expects: Some(String::new()),
        ..Options::default()
    });
    let id = refused(&client);
    assert_eq!(client.rex.state().server, None);
    client.rex.expect(id.clone());
    client.wait("the connection", State::is_connected);
    let (session, block) = client.session("a", &BlockSpec::command(&["cat"]));
    let mut terminal = client.rex.open_terminal(&session, &block).unwrap();
    next(&mut terminal);

    // A new run is the same server.
    known.stop();
    client.wait("the end", |state| !state.is_connected());
    known.run();
    client.wait("the new run", State::is_connected);
    let (session, block) = client.session("b", &BlockSpec::command(&["cat"]));

    std::fs::remove_file(&address).unwrap();
    symlink(other.socket(), &address).unwrap();
    known.stop();
    assert_ne!(refused(&client), id);
    let typed = Input::Text("for the known one".into());
    assert!(client.rex.input(&session, &block, &typed).is_err());
    assert!(
        client
            .rex
            .create_session(None, &BlockSpec::shell())
            .wait()
            .is_err()
    );
    let there = Client::connect(&other.socket());
    assert!(there.rex.state().sessions.is_empty());

    std::fs::remove_file(&address).unwrap();
    symlink(known.socket(), &address).unwrap();
    known.run();
    client.rex.retry_now();
    client.wait("the known one", State::is_connected);
}

#[test]
#[ignore = "needs the rex command"]
fn a_client_that_must_not_connect_does_not() {
    let server = Server::start();
    let client = Client::start(Options {
        address: server.socket().into(),
        connects: false,
        ..Options::default()
    });
    client.wait("the end", |state| {
        state.connection == ConnectionState::Closed
    });
    client.rex.retry_now();
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(client.rex.state().server, None);
}
