//! The notifications of the desktop: `org.freedesktop.Notifications` on the D-Bus session.
//!
//! The calls can take long, so a thread makes them. Another one hears the answers.

use crate::hosts::HostId;
use crate::untrusted::inert;
use futures::channel::mpsc::UnboundedSender;
use rex_client::BlockId;
use std::collections::HashMap;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use zbus::blocking::fdo::DBusProxy;
use zbus::blocking::{Connection, MessageIterator, connection::Builder};
use zbus::message::{Header, Type};
use zbus::zvariant::{DynamicType, Value};
use zbus::{MatchRule, Message};

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
/// A service that hangs does not hold the next notifications for longer.
const TIMEOUT: Duration = Duration::from_secs(5);

/// What a notification is about. There is one for each at a time.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Topic {
    /// The status of the program of a pane.
    Status(HostId, BlockId),
    /// What a program has asked to show.
    Said(HostId, BlockId),
    /// Many panes at once.
    Crowd,
    /// The one of the server of this computer.
    Tailscale,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// It takes the place of the one about the same topic.
    Show(Notification),
    Close(Topic),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Notification {
    pub topic: Topic,
    /// Another one for each order, to tell which one an [`Event`] is about.
    pub turn: u64,
    pub title: String,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Clicked(Click),
    /// The notification of this turn has gone, or could not be shown.
    Gone(Topic, u64),
}

/// The user has clicked a notification. With the token, the desktop lets the app come in front.
#[derive(Clone, Debug, PartialEq)]
pub struct Click {
    pub topic: Topic,
    pub token: Option<String>,
}

/// Starts the threads. `address`: another bus than the one of the session. The thread connects
/// with the first order.
pub fn start(address: Option<String>, events: UnboundedSender<Event>) -> Sender<Order> {
    let (sender, orders) = channel();
    thread::spawn(move || {
        let mut link: Option<Link> = None;
        for order in orders {
            let turn = match &order {
                Order::Show(shown) => Some((shown.topic.clone(), shown.turn)),
                Order::Close(_) => None,
            };
            let open = link
                .take()
                .filter(Link::is_open)
                .map_or_else(|| Link::open(address.as_deref(), &events), Ok);
            let done = open.and_then(|open| link.insert(open).obey(order));
            if let Err(error) = done {
                eprintln!("dinorex: a notification does not show: {error}");
                if let Some((topic, turn)) = turn {
                    // It fails only when the app is closing.
                    let _ = events.unbounded_send(Event::Gone(topic, turn));
                }
            }
        }
    });
    sender
}

/// What the service has on screen for this app.
struct Desk {
    /// The service. Another one gives the same numbers to other notifications.
    owner: String,
    /// The topics with their turns, by the number that the service gave.
    shown: HashMap<u32, (Topic, u64)>,
    /// Whether the body can have markup, once the service has said it.
    has_markup: Option<bool>,
    events: UnboundedSender<Event>,
}

impl Desk {
    fn number(&self, topic: &Topic) -> Option<u32> {
        let mut all = self.shown.iter();
        all.find(|(_, (other, _))| other == topic)
            .map(|(id, _)| *id)
    }

    fn tell(&self, event: Event) {
        // It fails only when the app is closing.
        let _ = self.events.unbounded_send(event);
    }

    /// A service that has just started has nothing of the one before.
    fn serve_by(&mut self, owner: &str) {
        if self.owner == owner {
            return;
        }
        self.owner = owner.to_owned();
        self.has_markup = None;
        for (_, (topic, turn)) in std::mem::take(&mut self.shown) {
            self.tell(Event::Gone(topic, turn));
        }
    }
}

type Shared = Arc<Mutex<Desk>>;

fn lock(desk: &Shared) -> MutexGuard<'_, Desk> {
    desk.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A connection to the bus.
struct Link {
    connection: Connection,
    desk: Shared,
    /// It ends with the connection.
    hearing: JoinHandle<()>,
}

impl Link {
    fn open(address: Option<&str>, events: &UnboundedSender<Event>) -> zbus::Result<Self> {
        let builder = match address {
            Some(address) => Builder::address(address)?,
            None => Builder::session()?,
        };
        let connection = builder.method_timeout(TIMEOUT).build()?;
        let desk = Arc::new(Mutex::new(Desk {
            owner: String::new(),
            shown: HashMap::new(),
            has_markup: None,
            events: events.clone(),
        }));
        // One line for all the messages, that keeps their order. Before the first notification,
        // whose click must be heard.
        let messages = MessageIterator::from(&connection);
        let bus = DBusProxy::new(&connection)?;
        let signals = || MatchRule::builder().msg_type(Type::Signal);
        bus.add_match_rule(signals().interface(NAME)?.build())?;
        let owners = signals().sender("org.freedesktop.DBus")?;
        bus.add_match_rule(owners.member("NameOwnerChanged")?.arg(0, NAME)?.build())?;
        let heard = desk.clone();
        Ok(Self {
            connection,
            desk,
            hearing: thread::spawn(move || hear(messages, &heard)),
        })
    }

    fn is_open(&self) -> bool {
        !self.hearing.is_finished()
    }

    fn call(
        &self,
        method: &str,
        body: &(impl serde::Serialize + DynamicType),
    ) -> zbus::Result<Message> {
        self.connection
            .call_method(Some(NAME), PATH, Some(NAME), method, body)
    }

    fn has_markup(&self) -> zbus::Result<bool> {
        let answer = self.call("GetCapabilities", &())?;
        let names: Vec<String> = answer.body().deserialize()?;
        Ok(names.iter().any(|name| name == "body-markup"))
    }

    fn obey(&self, order: Order) -> zbus::Result<()> {
        // The answer has the number that a click names: no click is read before it.
        let mut desk = lock(&self.desk);
        match order {
            Order::Show(Notification {
                topic,
                turn,
                title,
                body,
            }) => {
                if desk.has_markup.is_none() {
                    desk.has_markup = self.has_markup().ok();
                }
                let body = match desk.has_markup {
                    Some(false) => inert(&body),
                    // Without an answer, a program must not write markup either.
                    _ => escaped(&inert(&body)),
                };
                // The app has its own sounds.
                let hints = HashMap::from([
                    ("desktop-entry", Value::from("dinorex")),
                    ("suppress-sound", Value::from(true)),
                ]);
                let actions: &[&str] = &["default", "Open"];
                let replaced = desk.number(&topic).unwrap_or(0);
                let icon = "";
                let answer = self.call(
                    "Notify",
                    &(
                        "dinorex",
                        replaced,
                        icon,
                        inert(&title),
                        body,
                        actions,
                        hints,
                        -1,
                    ),
                )?;
                let id = answer.body().deserialize()?;
                desk.serve_by(sender(&answer.header()));
                desk.shown.retain(|_, (other, _)| *other != topic);
                desk.shown.insert(id, (topic, turn));
            }
            Order::Close(topic) => {
                if let Some(id) = desk.number(&topic) {
                    desk.shown.remove(&id);
                    self.call("CloseNotification", &(id,))?;
                }
            }
        }
        Ok(())
    }
}

fn sender<'a>(header: &'a Header) -> &'a str {
    header.sender().map_or("", |sender| sender.as_str())
}

fn hear(messages: MessageIterator, desk: &Shared) {
    // It comes just before the click.
    let mut token = None;
    for message in messages.flatten() {
        if message.message_type() != Type::Signal {
            continue;
        }
        let (body, header) = (message.body(), message.header());
        let mut desk = lock(desk);
        let member = header.member().map_or("", |name| name.as_str());
        if member == "NameOwnerChanged" {
            // An answer of the new service can come before this.
            if let Ok((NAME, before, now)) = body.deserialize::<(&str, &str, &str)>()
                && desk.owner == before
            {
                desk.serve_by(now);
            }
            continue;
        }
        if desk.owner != sender(&header) {
            continue;
        }
        match member {
            "ActivationToken" => token = body.deserialize::<(u32, String)>().ok(),
            "ActionInvoked" => {
                let Ok((id, _)) = body.deserialize::<(u32, &str)>() else {
                    continue;
                };
                let token = token.take().filter(|(other, _)| *other == id);
                if let Some((topic, _)) = desk.shown.get(&id).cloned() {
                    let token = token.map(|(_, token)| token);
                    desk.tell(Event::Clicked(Click { topic, token }));
                }
            }
            "NotificationClosed" => {
                if let Ok((id, _)) = body.deserialize::<(u32, u32)>()
                    && let Some((topic, turn)) = desk.shown.remove(&id)
                {
                    desk.tell(Event::Gone(topic, turn));
                }
            }
            _ => {}
        }
    }
    // The connection is lost.
    lock(desk).serve_by("");
}

/// The body can have markup: a program must not write any.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
#[path = "desktop_tests.rs"]
mod tests;
