//! Events of the blocks that this client uses for its own work. The app does not see them.

use std::collections::HashMap;

use serde_json::Value;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::ids::{BlockId, ClientId};

/// Someone connected to a tunnel that listens on the server.
pub(crate) const CONNECTION: &str = "connection_requested";

/// The name of an event, and what it says.
pub(crate) type News = (String, Value);

#[derive(Default)]
pub(crate) struct Watchers(HashMap<BlockId, Watcher>);

struct Watcher {
    sender: UnboundedSender<News>,
    /// Until someone watches.
    early: Option<UnboundedReceiver<News>>,
}

impl Watcher {
    fn new() -> Self {
        let (sender, early) = unbounded_channel();
        Watcher {
            sender,
            early: Some(early),
        }
    }
}

impl Watchers {
    /// The events of this block from now on, until it is closed.
    pub fn watch(&mut self, block: &BlockId) -> UnboundedReceiver<News> {
        let watcher = self.0.entry(block.clone()).or_insert_with(Watcher::new);
        watcher.early.take().unwrap_or_else(|| {
            *watcher = Watcher::new();
            watcher.early.take().expect("it was just made")
        })
    }

    /// Gives the event to who watches the block. Gives it back when nobody does. `me` is this
    /// client: the tunnels of the others tell about their connections too.
    pub fn send(&mut self, me: Option<&ClientId>, block: &BlockId, news: News) -> Option<News> {
        let (name, payload) = news;
        // Someone can connect to a new tunnel before the answer says which block it is.
        if name == CONNECTION && me.is_some_and(|me| payload["client"] == *me.as_str()) {
            self.0.entry(block.clone()).or_insert_with(Watcher::new);
        }
        match self.0.get(block) {
            Some(watcher) => watcher
                .sender
                .send((name, payload))
                .err()
                .map(|news| news.0),
            None => Some((name, payload)),
        }
    }

    pub fn closed(&mut self, block: &BlockId) {
        self.0.remove(block);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_connection_before_the_watch_is_kept() {
        let mut watchers = Watchers::default();
        let block = BlockId::new("block:1");
        let me = ClientId::new("client:me");
        let mut send = |name: &str, client: &str| {
            let news = (name.to_owned(), json!({ "client": client }));
            watchers.send(Some(&me), &block, news).is_none()
        };
        assert!(!send("bell", "client:me"));
        assert!(!send(CONNECTION, "client:other"));
        assert!(send(CONNECTION, "client:me"));
        let mut news = watchers.watch(&block);
        let bell = ("bell".to_owned(), Value::Null);
        assert_eq!(watchers.send(Some(&me), &block, bell), None);
        assert_eq!(news.try_recv().unwrap().0, CONNECTION);
        assert_eq!(news.try_recv().unwrap().0, "bell");
        watchers.closed(&block);
        assert!(news.blocking_recv().is_none());
    }
}
