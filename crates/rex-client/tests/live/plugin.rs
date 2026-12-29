//! Addresses that only the `rex` command knows.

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
    far.program("rex-with-plugin", &script);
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

#[test]
#[ignore = "needs the rex command"]
fn a_sign_in_left_undone_waits_for_the_user() {
    let far = Server::start();
    let script = "#!/bin/sh\necho x >> tries\necho 'visit https://login.example/a' >&2\nexit 1\n";
    let script = script.replace("tries", &far.folder.join("tries").display().to_string());
    far.program("rex-without-user", &script);
    let client = Client::start(Options {
        address: Address::read("foo://studio").unwrap(),
        programs: Programs {
            rex: far.folder.join("rex-without-user"),
            ..Programs::default()
        },
        same_computer: false,
        ..Options::default()
    });
    client.wait("the end", |state| {
        matches!(&state.connection, ConnectionState::Failed(Error::NotSignedIn { said })
            if said.contains("login.example"))
    });
    std::thread::sleep(std::time::Duration::from_secs(1));
    let tries = std::fs::read_to_string(far.folder.join("tries")).unwrap();
    assert_eq!(tries.lines().count(), 1);
}
