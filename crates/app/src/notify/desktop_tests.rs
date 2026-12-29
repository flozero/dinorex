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
        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address"])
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

    fn get_capabilities(&self) -> Vec<String> {
        vec!["body".into(), "body-markup".into()]
    }
}

/// A desktop that keeps what it is asked.
pub struct Desktop {
    asked: Receiver<Asked>,
    connection: Connection,
}

impl Desktop {
    pub fn start(bus: &Bus) -> Self {
        let (sender, asked) = channel();
        let service = Service {
            asked: sender,
            last: 0,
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

    pub fn click(&self, id: u32, token: &str) {
        let emit = |name: &str, body: (u32, &str)| {
            let to = None::<&str>;
            let sent = self.connection.emit_signal(to, PATH, NAME, name, &body);
            sent.unwrap();
        };
        emit("ActivationToken", (id, token));
        emit("ActionInvoked", (id, "default"));
    }
}

fn next_click(clicks: &mut UnboundedReceiver<Click>) -> Click {
    let start = Instant::now();
    loop {
        if let Ok(click) = clicks.try_recv() {
            return click;
        }
        assert!(start.elapsed() < Duration::from_secs(5), "no click");
        thread::sleep(Duration::from_millis(10));
    }
}

fn show(pane: &str, body: &str) -> Order {
    Order::Show {
        topic: Topic::Status(crate::hosts::HERE, BlockId::new(pane)),
        title: "Claude is done".into(),
        body: body.into(),
    }
}

#[test]
#[ignore = "needs dbus-daemon"]
fn a_notification_is_replaced_clicked_and_closed() {
    let bus = Bus::start();
    let desktop = Desktop::start(&bus);
    let (sender, mut clicks) = unbounded();
    let orders = start(Some(bus.address.clone()), sender);
    let shown = |id, body: &str| Asked::Notify {
        id,
        title: "Claude is done".into(),
        body: body.into(),
    };

    orders.send(show("a", "<b>1 & 2</b>")).unwrap();
    assert_eq!(desktop.next(), shown(1, "&lt;b&gt;1 &amp; 2&lt;/b&gt;"));
    orders.send(show("b", "other")).unwrap();
    assert_eq!(desktop.next(), shown(2, "other"));
    orders.send(show("a", "again")).unwrap();
    assert_eq!(desktop.next(), shown(1, "again"));

    desktop.click(1, "the token");
    let click = next_click(&mut clicks);
    assert_eq!(
        click.topic,
        Topic::Status(crate::hosts::HERE, BlockId::new("a"))
    );
    assert_eq!(click.token.as_deref(), Some("the token"));

    orders.send(Order::Close(click.topic.clone())).unwrap();
    assert_eq!(desktop.next(), Asked::Close(1));
    // It is not there any more.
    orders.send(Order::Close(click.topic)).unwrap();
    assert!(desktop.is_quiet());
}
