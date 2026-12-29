//! With a bus and a notification service of our own: the ones of the user stay out of this.

use super::*;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use zbus::blocking::Connection;

const PATH: &str = "/org/freedesktop/Notifications";
const NAME: &str = "org.freedesktop.Notifications";

/// A bus that stops with the test.
pub struct Bus {
    daemon: Child,
    pub address: String,
}

impl Bus {
    pub fn start() -> Self {
        Self::start_with(&[])
    }

    fn start_with(options: &[String]) -> Self {
        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address"])
            .args(options)
            .stdout(Stdio::piped())
            .spawn()
            .expect("dbus-daemon starts");
        let mut address = String::new();
        let out = daemon.stdout.take().unwrap();
        BufReader::new(out).read_line(&mut address).unwrap();
        Self {
            daemon,
            address: address.trim().to_owned(),
        }
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

#[derive(Debug, PartialEq)]
pub enum Asked {
    Notify {
        id: u32,
        title: String,
        body: String,
    },
    Close(u32),
}

struct Service {
    asked: Sender<Asked>,
    last: u32,
    /// `None`: it does not answer.
    capabilities: Option<Vec<String>>,
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Service {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &mut self,
        _app: String,
        replaced: u32,
        _icon: String,
        title: String,
        body: String,
        _actions: Vec<String>,
        _hints: HashMap<String, zbus::zvariant::OwnedValue>,
        _timeout: i32,
    ) -> u32 {
        let id = match replaced {
            0 => self.last + 1,
            replaced => replaced,
        };
        self.last = self.last.max(id);
        self.asked.send(Asked::Notify { id, title, body }).unwrap();
        id
    }

    fn close_notification(&self, id: u32) {
        self.asked.send(Asked::Close(id)).unwrap();
    }

    fn get_capabilities(&self) -> zbus::fdo::Result<Vec<String>> {
        let unknown = || zbus::fdo::Error::Failed("not now".into());
        self.capabilities.clone().ok_or_else(unknown)
    }
}

/// A desktop that keeps what it is asked.
pub struct Desktop {
    asked: Receiver<Asked>,
    connection: Connection,
}

impl Desktop {
    pub fn start(bus: &Bus) -> Self {
        Self::start_with(bus, Some(&["body", "body-markup"]))
    }

    fn start_with(bus: &Bus, capabilities: Option<&[&str]>) -> Self {
        let (sender, asked) = channel();
        let names = |names: &[&str]| names.iter().map(|name| name.to_string()).collect();
        let service = Service {
            asked: sender,
            last: 0,
            capabilities: capabilities.map(names),
        };
        let connection = Builder::address(bus.address.as_str()).unwrap();
        let connection = connection.name(NAME).unwrap();
        let connection = connection.serve_at(PATH, service).unwrap();
        Self {
            asked,
            connection: connection.build().unwrap(),
        }
    }

    pub fn next(&self) -> Asked {
        let wait = Duration::from_secs(5);
        self.asked.recv_timeout(wait).expect("it is asked")
    }

    pub fn is_quiet(&self) -> bool {
        self.asked.recv_timeout(Duration::from_millis(300)).is_err()
    }

    fn emit(&self, name: &str, body: &(impl serde::Serialize + DynamicType)) {
        let to = None::<&str>;
        let sent = self.connection.emit_signal(to, PATH, NAME, name, body);
        sent.unwrap();
    }

    pub fn click(&self, id: u32, token: &str) {
        self.emit("ActivationToken", &(id, token));
        self.emit("ActionInvoked", &(id, "default"));
    }

    /// Its time is over.
    fn expire(&self, id: u32) {
        self.emit("NotificationClosed", &(id, 1u32));
    }

    fn stop(self) {
        self.connection.close().unwrap();
    }
}

fn next_event(events: &mut UnboundedReceiver<Event>) -> Event {
    let start = Instant::now();
    loop {
        if let Ok(event) = events.try_recv() {
            return event;
        }
        assert!(start.elapsed() < Duration::from_secs(5), "no event");
        thread::sleep(Duration::from_millis(10));
    }
}

fn status(pane: &str) -> Topic {
    Topic::Status(crate::hosts::HERE, BlockId::new(pane))
}

fn show(pane: &str, turn: u64, body: &str) -> Order {
    Order::Show(Notification {
        topic: status(pane),
        turn,
        title: "Claude is done".into(),
        body: body.into(),
    })
}

fn shown(id: u32, body: &str) -> Asked {
    Asked::Notify {
        id,
        title: "Claude is done".into(),
        body: body.into(),
    }
}

#[test]
#[ignore = "needs dbus-daemon"]
fn a_notification_is_replaced_clicked_and_closed() {
    let bus = Bus::start();
    let desktop = Desktop::start(&bus);
    let (sender, mut events) = unbounded();
    let orders = start(Some(bus.address.clone()), sender);

    orders.send(show("a", 1, "one")).unwrap();
    assert_eq!(desktop.next(), shown(1, "one"));
    orders.send(show("b", 2, "other")).unwrap();
    assert_eq!(desktop.next(), shown(2, "other"));
    orders.send(show("a", 3, "again")).unwrap();
    assert_eq!(desktop.next(), shown(1, "again"));

    desktop.click(1, "the token");
    let click = Click {
        topic: status("a"),
        token: Some("the token".into()),
    };
    assert_eq!(next_event(&mut events), Event::Clicked(click));
    desktop.expire(2);
    assert_eq!(next_event(&mut events), Event::Gone(status("b"), 2));

    orders.send(Order::Close(status("a"))).unwrap();
    assert_eq!(desktop.next(), Asked::Close(1));
    // It is not there any more.
    orders.send(Order::Close(status("a"))).unwrap();
    assert!(desktop.is_quiet());
}

#[test]
#[ignore = "needs dbus-daemon"]
fn a_program_writes_no_markup() {
    let written = "<b>R&D</b>";
    let body_with = |capabilities: Option<&[&str]>| {
        let bus = Bus::start();
        let desktop = Desktop::start_with(&bus, capabilities);
        let (sender, _events) = unbounded();
        let orders = start(Some(bus.address.clone()), sender);
        orders.send(show("a", 1, written)).unwrap();
        match desktop.next() {
            Asked::Notify { body, .. } => body.replace('\u{200c}', ""),
            other => panic!("{other:?}"),
        }
    };
    let escaped = "&lt;b&gt;R&amp;D&lt;/b&gt;";
    assert_eq!(body_with(Some(&["body", "body-markup"])), escaped);
    assert_eq!(body_with(Some(&["body"])), written);
    assert_eq!(body_with(None), escaped);
}

#[test]
#[ignore = "needs dbus-daemon"]
fn a_service_that_starts_again_has_other_numbers() {
    let bus = Bus::start();
    let desktop = Desktop::start(&bus);
    let (sender, mut events) = unbounded();
    let orders = start(Some(bus.address.clone()), sender);
    orders.send(show("a", 1, "one")).unwrap();
    assert_eq!(desktop.next(), shown(1, "one"));
    desktop.stop();
    assert_eq!(next_event(&mut events), Event::Gone(status("a"), 1));

    // The first number is now for another app.
    let desktop = Desktop::start_with(&bus, Some(&["body"]));
    let other = Builder::address(bus.address.as_str())
        .unwrap()
        .build()
        .unwrap();
    let new: &[&str] = &[];
    let hints = HashMap::<&str, Value>::new();
    let asked = ("other", 0u32, "", "Mail", "", new, hints, -1);
    other
        .call_method(Some(NAME), PATH, Some(NAME), "Notify", &asked)
        .unwrap();
    desktop.next();
    desktop.click(1, "");
    orders.send(Order::Close(status("a"))).unwrap();
    assert!(desktop.is_quiet());
    assert!(events.try_recv().is_err());
    orders.send(show("a", 2, "two <")).unwrap();
    assert_eq!(desktop.next(), shown(2, "two \u{200c}<\u{200c}"));
}

#[test]
#[ignore = "needs dbus-daemon"]
fn a_bus_that_comes_late_or_comes_back_is_used() {
    let name = format!("dinorex-bus-{}", std::process::id());
    let socket = std::env::temp_dir().join(name);
    let address = format!("unix:path={}", socket.display());
    let (sender, mut events) = unbounded();
    let orders = start(Some(address.clone()), sender);
    orders.send(show("a", 1, "nobody")).unwrap();
    assert_eq!(next_event(&mut events), Event::Gone(status("a"), 1));

    for turn in 2..4 {
        let bus = Bus::start_with(&[format!("--address={address}")]);
        let desktop = Desktop::start(&bus);
        orders.send(show("a", turn, "here")).unwrap();
        assert_eq!(desktop.next(), shown(1, "here"));
        drop(bus);
        assert_eq!(next_event(&mut events), Event::Gone(status("a"), turn));
        let _ = std::fs::remove_file(&socket);
    }
}
