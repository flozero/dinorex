//! The notifications of the desktop: `org.freedesktop.Notifications` on the D-Bus session.
//!
//! The calls can take long, so a thread makes them. Another one hears the clicks.

use crate::hosts::HostId;
use futures::channel::mpsc::UnboundedSender;
use rex_client::BlockId;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use zbus::blocking::{Connection, MessageIterator, connection::Builder};
use zbus::zvariant::Value;

/// What a notification is about. There is one for each at a time.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Topic {
    /// The status of the program of a pane.
    Status(HostId, BlockId),
    /// What a program has asked to show.
    Said(HostId, BlockId),
    /// Many panes at once.
    Crowd,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// Plain texts. It takes the place of the one about the same topic.
    Show {
        topic: Topic,
        title: String,
        body: String,
    },
    Close(Topic),
}

/// The user has clicked a notification. With the token, the desktop lets the app come in front.
#[derive(Clone, Debug, PartialEq)]
pub struct Click {
    pub topic: Topic,
    pub token: Option<String>,
}

#[zbus::proxy(
    interface = "org.freedesktop.Notifications",
    default_service = "org.freedesktop.Notifications",
    default_path = "/org/freedesktop/Notifications",
    gen_async = false,
    blocking_name = "Service"
)]
trait Notifications {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: &[&str],
        hints: HashMap<&str, Value<'_>>,
        expire_timeout: i32,
    ) -> zbus::Result<u32>;
    fn close_notification(&self, id: u32) -> zbus::Result<()>;
    fn get_capabilities(&self) -> zbus::Result<Vec<String>>;
}

/// The notifications on the desktop, by the number that it gave them.
type Shown = Arc<Mutex<HashMap<u32, Topic>>>;

fn lock(shown: &Shown) -> MutexGuard<'_, HashMap<u32, Topic>> {
    shown.lock().unwrap_or_else(PoisonError::into_inner)
}

fn number(shown: &HashMap<u32, Topic>, topic: &Topic) -> Option<u32> {
    let mut all = shown.iter();
    all.find(|(_, other)| *other == topic).map(|(id, _)| *id)
}

/// Starts the threads. `address`: another bus than the one of the session. The thread connects
/// with the first order.
pub fn start(address: Option<String>, clicks: UnboundedSender<Click>) -> Sender<Order> {
    let (sender, orders) = channel();
    thread::spawn(move || {
        if let Err(error) = follow(address, &orders, clicks) {
            eprintln!("dinorex: no notifications on the desktop: {error}");
        }
    });
    sender
}

fn follow(
    address: Option<String>,
    orders: &Receiver<Order>,
    clicks: UnboundedSender<Click>,
) -> zbus::Result<()> {
    let Ok(first) = orders.recv() else {
        return Ok(());
    };
    let connection = match address {
        Some(address) => Builder::address(address.as_str())?.build()?,
        None => Connection::session()?,
    };
    let service = Service::new(&connection)?;
    let shown = Shown::default();
    // Before the first notification, whose click must be heard.
    let signals = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.Notifications")?
        .build();
    let signals = MessageIterator::for_match_rule(signals, &connection, None)?;
    let heard = shown.clone();
    thread::spawn(move || hear(signals, &heard, &clicks));

    let capabilities = service.get_capabilities().unwrap_or_default();
    let has_markup = capabilities.iter().any(|name| name == "body-markup");
    for order in std::iter::once(first).chain(orders.iter()) {
        if let Err(error) = obey(order, &service, &shown, has_markup) {
            eprintln!("dinorex: a notification does not show: {error}");
        }
    }
    Ok(())
}

fn obey(order: Order, service: &Service, shown: &Shown, has_markup: bool) -> zbus::Result<()> {
    // The answer has the number that a click names: no click is read before it.
    let mut shown = lock(shown);
    match order {
        Order::Show { topic, title, body } => {
            let body = if has_markup { escaped(&body) } else { body };
            let before = number(&shown, &topic);
            // The app has its own sounds.
            let hints = HashMap::from([
                ("desktop-entry", Value::from("dinorex")),
                ("suppress-sound", Value::from(true)),
            ]);
            let actions = ["default", "Open"];
            let replaced = before.unwrap_or(0);
            let id = service.notify("dinorex", replaced, "", &title, &body, &actions, hints, -1)?;
            shown.retain(|_, other| *other != topic);
            shown.insert(id, topic);
        }
        Order::Close(topic) => {
            if let Some(id) = number(&shown, &topic) {
                shown.remove(&id);
                service.close_notification(id)?;
            }
        }
    }
    Ok(())
}

fn hear(signals: MessageIterator, shown: &Shown, clicks: &UnboundedSender<Click>) {
    // It comes just before the click.
    let mut token = None;
    for signal in signals.flatten() {
        let body = signal.body();
        let header = signal.header();
        let name = header.member().map(|name| name.as_str());
        match name {
            Some("ActivationToken") => token = body.deserialize::<(u32, String)>().ok(),
            Some("ActionInvoked") => {
                let Ok((id, _)) = body.deserialize::<(u32, String)>() else {
                    continue;
                };
                let token = token.take().filter(|(other, _)| *other == id);
                let topic = lock(shown).get(&id).cloned();
                if let Some(topic) = topic {
                    let token = token.map(|(_, token)| token);
                    // It fails only when the app is closing.
                    let _ = clicks.unbounded_send(Click { topic, token });
                }
            }
            Some("NotificationClosed") => {
                if let Ok((id, _)) = body.deserialize::<(u32, u32)>() {
                    lock(shown).remove(&id);
                }
            }
            _ => {}
        }
    }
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
