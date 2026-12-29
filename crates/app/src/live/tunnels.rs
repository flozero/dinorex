//! Ports of a server that is told to be on another computer.

use super::keys::Keyboard;
use super::*;
use crate::actions::Call;
use crate::hosts::{self, HERE};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

/// A program of the server that says hello to each connection.
fn greeter() -> u16 {
    greeter_at("127.0.0.1:0")
}

fn greeter_at(address: &str) -> u16 {
    let listener = TcpListener::bind(address).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            stream.write_all(b"hello").unwrap();
        }
    });
    port
}

fn heard(link: &str) -> String {
    let address = link.strip_prefix("http://").unwrap();
    let address = address.split('/').next().unwrap();
    let mut stream = TcpStream::connect(address).unwrap();
    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    let mut text = String::new();
    stream.read_to_string(&mut text).unwrap();
    text
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_link_of_the_server_opens_through_a_tunnel(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_files(false, cx);
    let port = greeter();
    let open = |test: &mut Keyboard| {
        test.app.workspace(0, |workspace, _, cx| {
            let place = crate::files::Place::current(workspace, cx).unwrap();
            let link = format!("http://127.0.0.1:{port}/page");
            workspace.open_address(&place, &link, cx);
        });
        test.app.rest();
        test.app.cx.opened_url().expect("no link opened")
    };
    let link = open(&mut test);
    assert!(link.ends_with("/page"), "{link}");
    // The program of the server has this port here already.
    assert!(!link.contains(&port.to_string()), "{link}");
    assert_eq!(heard(&link), "hello");
    // The same port is used again.
    assert_eq!(open(&mut test), link);

    test.perform(Call::from("client.host.close_port_forward"));
    test.press("enter escape");
    let address = link
        .strip_prefix("http://")
        .unwrap()
        .trim_end_matches("/page");
    assert!(TcpStream::connect(address).is_err());
    test.press("o k");
    assert_eq!(test.text(), "ok");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_link_never_shows_a_program_of_this_computer(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_files(false, cx);
    // Its port is free on `127.0.0.1`.
    let port = greeter_at("[::1]:0");
    test.app.workspace(0, |workspace, _, cx| {
        let place = crate::files::Place::current(workspace, cx).unwrap();
        workspace.open_address(&place, &format!("http://localhost:{port}/"), cx);
    });
    test.app.rest();
    let link = test.app.cx.opened_url().expect("no link opened");
    assert!(!link.contains(&port.to_string()), "{link}");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_port_is_forwarded_by_its_number(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_files(false, cx);
    let port = greeter();
    test.perform(Call::from("client.host.forward_port"));
    test.write(&port.to_string());
    test.press("enter");
    let title = format!("Port {port} Is Open Here");
    assert_eq!(test.app.notice(0), Some(title));
    let local = test.app.cx.update(|cx| {
        let tunnels = crate::tunnels::shared(cx).read(cx);
        tunnels.open()[0].local_port().unwrap()
    });
    assert_eq!(heard(&format!("http://127.0.0.1:{local}")), "hello");
    test.press("o k");
    assert_eq!(test.text(), "ok");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_same_computer_needs_no_tunnel(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_files(true, cx);
    let why_not = test.app.workspace(0, |workspace, _, cx| {
        actions::why_not(&Call::from("client.host.forward_port"), workspace, cx)
    });
    assert!(why_not.is_some());
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_port_of_this_computer_is_shared_with_the_server(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_files(false, cx);
    let port = greeter();
    let server = test.app.cx.update(|cx| hosts::name_of(&HERE, cx));
    let type_port = |test: &mut Keyboard| {
        test.perform(Call::from("dinorex.port.share"));
        test.write(&port.to_string());
        test.press("enter");
    };
    let wait_for = |test: &mut Keyboard, title: &str| {
        let end = Instant::now() + PATIENCE;
        while test.app.notice(0).as_deref() != Some(title) {
            assert!(Instant::now() < end, "never told: {title}");
            test.app.rest();
        }
    };
    let addresses = |test: &mut Keyboard| {
        test.app.cx.update(|cx| {
            let ports = crate::tunnels::shared(cx).read(cx).shared().iter();
            ports.filter_map(|port| port.address()).collect::<Vec<_>>()
        })
    };
    type_port(&mut test);
    wait_for(&mut test, &format!("Port {port} Is Open on {server}"));
    let before = addresses(&mut test);
    assert_eq!(heard(&format!("http://{}", before[0])), "hello");

    // The server takes another port when it starts again.
    test.restart_server();
    let title = format!("Port {port} Has a New Address on {server}");
    wait_for(&mut test, &title);
    let after = addresses(&mut test);
    assert_ne!(before, after);
    assert_eq!(heard(&format!("http://{}", after[0])), "hello");

    // The same number closes it.
    type_port(&mut test);
    assert!(addresses(&mut test).is_empty());
    test.press("escape");

    // And so does the page that closes the others.
    type_port(&mut test);
    wait_for(&mut test, &format!("Port {port} Is Open on {server}"));
    test.perform(Call::from("client.host.close_port_forward"));
    test.press("enter escape");
    assert!(addresses(&mut test).is_empty());
}
