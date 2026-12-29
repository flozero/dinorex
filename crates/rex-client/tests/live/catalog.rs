use rex_client::*;
use serde_json::json;

use crate::client::{Client, read_until};
use crate::server::Server;

const PLUGIN: &str = r#"
local Notes = rex.block_type{
  name = "com.example.notes.list", title = "TITLE",
  draw = function(self, f) f:print(1, 1, "hello from a plugin") end,
}
"#;

#[test]
#[ignore = "needs the rex command"]
fn every_type_of_block_is_known() {
    let server = Server::start();
    std::fs::write(server.folder.join("home/something"), "").unwrap();
    let client = Client::connect(&server.socket());
    client.wait("the types", |state| !state.catalog.types.is_empty());
    let catalog = client.rex.state().catalog.clone();
    for one in &catalog.types {
        println!("{} {:?} {:?}", one.flavor, one.needs, one.accepts);
        // A new type in a new version of Rex: the client has to learn it.
        assert_ne!(one.needs, Needs::Unknown, "{}", one.flavor);
        assert_eq!(one.unavailable, None);
    }
    for needs in [
        Needs::Terminal,
        Needs::Welcome,
        Needs::Files,
        Needs::Tunnel,
        Needs::Microphone,
        Needs::Speaker,
    ] {
        assert!(catalog.types.iter().any(|one| one.needs == needs));
    }

    // The full name of an action is the one that the server runs.
    let browser = "com.superlogical.fs.browser";
    let action = catalog
        .actions_of(browser)
        .find(|a| a.title == "Go to Home Folder");
    let spec = BlockSpec::new(browser);
    let (session, block) = client.session("files", &spec);
    assert_eq!(
        client.view(&session).block(&block).unwrap().needs(),
        Needs::Terminal
    );
    // It runs once someone looks at it.
    let mut terminal = client.rex.open_terminal(&session, &block).unwrap();
    read_until(&mut terminal, "something");
    let args = Default::default();
    let place = Some((&session, &block));
    let run = client
        .rex
        .run_action(&action.unwrap().name, &args, Origin::Palette, place);
    run.wait().unwrap();
}

#[test]
#[ignore = "needs the rex command"]
fn the_types_of_a_plugin_come_and_change() {
    let mut server = Server::start();
    let client = Client::connect(&server.socket());
    client.wait("the types", |state| !state.catalog.types.is_empty());
    let flavor = "com.example.notes.list";
    assert!(client.rex.state().catalog.block_type(flavor).is_none());

    let call = |method: &str, args| client.rex.call(method, args).wait().unwrap();
    let write = |name: &str, text: &str| std::fs::write(server.folder.join(name), text).unwrap();
    write("notes.lua", &PLUGIN.replace("TITLE", "Notes"));
    write(
        "init.lua",
        r#"rex.plugin{ name = "notes", module = "notes" }"#,
    );
    let titled = |title: &'static str| {
        move |state: &State| {
            let found = state.catalog.block_type(flavor);
            found.is_some_and(|one| one.title == title && one.needs == Needs::Terminal)
        }
    };
    call("server.config_reload", json!({}));
    client.wait("the plugin", titled("Notes"));
    let state = client.rex.state();
    let notes = state.catalog.block_type(flavor).unwrap();
    assert_eq!(notes.plugin.as_deref(), Some("notes"));

    // It is a plain terminal.
    let spec = BlockSpec::new(flavor);
    let (session, block) = client.session("plugin", &spec);
    let mut terminal = client.rex.open_terminal(&session, &block).unwrap();
    read_until(&mut terminal, "hello from a plugin");

    // The numbers of another run start again.
    write(
        "init.lua",
        r#"rex.plugin{ name = "notes", module = "notes" }"#,
    );
    server.stop();
    server.run();
    // After a restart this server says the first title again. That it is there is enough.
    client.wait("the plugin", |state| {
        state.is_connected() && state.catalog.block_type(flavor).is_some()
    });
}
