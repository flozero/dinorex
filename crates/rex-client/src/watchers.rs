//! Events of the blocks that this client uses for its own work. The app does not see them.

use std::collections::HashMap;

use serde_json::Value;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::ids::BlockId;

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

    /// Gives the event to who watches the block. Gives it back when nobody does.
    pub fn send(&mut self, block: &BlockId, name: String, payload: Value) -> Option<News> {
        // Someone can connect to a new tunnel before the answer says which block it is.
        if name == CONNECTION && !self.0.contains_key(block) {
            self.0.insert(block.clone(), Watcher::new());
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
    use super::*;

    #[test]
    fn a_connection_before_the_watch_is_kept() {
        let mut watchers = Watchers::default();
        let block = BlockId::new("block:1");
        let bell = watchers.send(&block, "bell".into(), Value::Null);
        assert_eq!(bell, Some(("bell".into(), Value::Null)));
        assert_eq!(watchers.send(&block, CONNECTION.into(), Value::Null), None);
        let mut news = watchers.watch(&block);
        assert_eq!(watchers.send(&block, "bell".into(), Value::Null), None);
        assert_eq!(news.try_recv().unwrap().0, CONNECTION);
        assert_eq!(news.try_recv().unwrap().0, "bell");
        watchers.closed(&block);
        assert!(news.blocking_recv().is_none());
    }
}
