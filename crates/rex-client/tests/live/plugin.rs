//! Addresses that only the `rex` command knows.

use std::os::unix::fs::PermissionsExt;

use rex_client::*;

use crate::client::*;
use crate::server::Server;

#[test]
#[ignore = "needs the rex command"]
fn the_command_carries_the_address_of_a_plugin() {
    let far = Server::start();
    let folder = &far.folder;
    // No plugin is installed: this one changes the address, and the real command does the rest.
    let rex = folder.join("rex-with-plugin");
    let script = format!(
        r#"#!/bin/sh
        [ "$1 $2" = "-S foo://studio" ] || exit 9
        shift 2
        echo "dialing studio" >&2
        exec env -i PATH="$PATH" HOME="{folder}/home" XDG_RUNTIME_DIR="{folder}/run" \
            rex -S "unix://{folder}/rex.sock" "$@"
        "#,
        folder = folder.display(),
    );
    std::fs::write(&rex, script).unwrap();
    std::fs::set_permissions(&rex, std::fs::Permissions::from_mode(0o700)).unwrap();
    let connect = |address: &str| {
        Client::start(Options {
            address: Address::read(address).unwrap(),
            programs: Programs {
                rex: rex.clone(),
                ..Programs::default()
            },
            same_computer: false,
            ..Options::default()
        })
    };
    let client = connect("foo://studio");
    client.wait("the connection", State::is_connected);
    let (session, block) = client.session(
        "a",
        &BlockSpec::command(&["sh", "-c", "echo from afar; cat"]),
    );
    let mut terminal = client.rex.open_terminal(&session, &block).unwrap();
    read_until(&mut terminal, "from afar");

    let refused = connect("foo://attic");
    refused.wait("the error", |state| {
        !matches!(state.connection, ConnectionState::Connecting)
    });
    assert!(!refused.rex.state().is_connected());
}
