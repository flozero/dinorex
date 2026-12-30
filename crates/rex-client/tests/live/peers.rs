//! Blocks that live on another host than the server of their session.

use rex_client::*;
use serde_json::json;

use crate::client::*;
use crate::folder::soon;
use crate::server::{Proxy, Server};

#[test]
#[ignore = "needs the rex command"]
fn a_block_of_another_host_goes_straight_to_it() {
    let (near, far) = (Server::start(), Server::start());
    let peers = Peers::default();
    let connect = |socket: std::path::PathBuf| {
        let options = Options {
            address: socket.into(),
            peers: peers.clone(),
            ..Options::default()
        };
        let client = Client::start(options);
        client.wait("the connection", State::is_connected);
        client
    };
    let client = connect(near.socket());
    let address = format!("unix://{}", far.socket().display());
    let host = json!({"host": {"label": "far", "endpoints": [address]}});
    let host = client.rex.call("hosts.put", host).wait().unwrap();

    let (session, _) = client.session("a", &BlockSpec::command(&["cat"]));
    let block = json!({
        "flavor": "com.superlogical.terminal.shell",
        "host": host["host"]["id"],
        "options": {"command": ["cat"]},
    });
    let made = json!({"session_id": session, "layout": {"block": block}});
    // The server takes a moment to reach the host.
    soon("a block over there", || {
        let call = client.rex.call("session.new_window", made.clone());
        call.wait().is_ok()
    });
    let blocks = |state: &State| -> Vec<Block> {
        let session = state.session(&session).unwrap();
        session.blocks().cloned().collect()
    };
    client.wait("the block", |state| blocks(state).len() == 2);
    let own = client.rex.state().server.clone().unwrap().host_id.clone();
    let all = blocks(&client.rex.state());
    let block = all.iter().find(|block| block.host_id != own).unwrap();

    let proxy = Proxy::start(&far);
    let other = connect(proxy.socket.clone());
    assert_eq!(proxy.connections(), 1);
    let mut terminal = client.rex.open_terminal(&session, &block.id).unwrap();
    let shows = |terminal: &mut TerminalStream, text: &str| {
        // After a lost connection too, a picture comes first.
        while !matches!(next(terminal), TerminalOutput::Snapshot(_)) {}
        let typed = Input::Paste(text.to_owned());
        client.rex.input(&session, &block.id, &typed).unwrap();
        let mut seen = Vec::new();
        while !String::from_utf8_lossy(&seen).contains(text) {
            if let TerminalOutput::Bytes(bytes) = next(terminal) {
                seen.extend_from_slice(&bytes);
            }
        }
    };
    shows(&mut terminal, "the known way");
    assert_eq!(proxy.connections(), 1, "it only says that it is this host");

    other.rex.vouch(true);
    drop(terminal);
    let mut terminal = client.rex.open_terminal(&session, &block.id).unwrap();
    let mut shows = |text: &str| shows(&mut terminal, text);
    shows("straight");
    // More than one when the server had not seen yet that the stream before was over.
    assert!(proxy.connections() > 1);

    // Without the other client, the server of the session is the way.
    drop(other);
    proxy.mute();
    proxy.cut();
    shows("around");
}
