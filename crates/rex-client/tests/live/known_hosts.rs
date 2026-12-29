//! The hosts that the server knows, and a block that it starts on one of them.

use rex_client::*;
use serde_json::json;

use crate::client::*;
use crate::folder::soon;
use crate::server::Server;

#[test]
#[ignore = "needs the rex command"]
fn the_list_follows_the_server() {
    let (near, far) = (Server::start(), Server::start());
    let client = Client::connect(&near.socket());
    let address = format!("unix://{}", far.socket().display());
    let host = json!({"host": {"label": "far", "endpoints": [address]}});
    client.rex.call("hosts.put", host).wait().unwrap();
    client.wait("the host", |state| state.known_hosts.len() == 1);
    let host = client.rex.state().known_hosts[0].clone();
    assert_eq!((host.name(), &host.endpoints), ("far", &vec![address]));

    let shell = BlockSpec::command(&["cat"]).on_host(&host.id);
    // The server takes a moment to reach the host.
    soon("a block over there", || {
        client.rex.create_session(Some("a"), &shell).wait().is_ok()
    });
    client.wait("the session", |state| state.sessions.len() == 1);
    let state = client.rex.state();
    let block = state.sessions[0].blocks().next().unwrap();
    assert_ne!(block.host_id, state.server.as_ref().unwrap().host_id);

    let gone = json!({"id": host.id});
    client.rex.call("hosts.remove", gone).wait().unwrap();
    client.wait("no host", |state| state.known_hosts.is_empty());
}
