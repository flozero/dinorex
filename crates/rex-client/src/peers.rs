//! The other clients of the same program. A block can live on another host than the server of its
//! session: when one of them is connected to that host, and the user has vouched for it, the terminal
//! goes straight to it.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, Weak};

use crate::dial::Way;
use crate::ids::BlockId;
use crate::shared::{Shared, lock};

/// Give the same one to each client that may help the others.
#[derive(Clone, Default)]
pub struct Peers(Arc<Mutex<Vec<Weak<Shared>>>>);

impl std::fmt::Debug for Peers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Peers")
    }
}

impl Peers {
    pub(crate) fn join(&self, client: &Arc<Shared>) {
        let mut clients = lock(&self.0);
        clients.retain(|client| client.strong_count() > 0);
        clients.push(Arc::downgrade(client));
    }

    /// The way to the host of this block. `None` when the server of the session is the way.
    pub(crate) fn way_to(&self, block: &str, of: &Shared) -> Option<Way> {
        let state = of.model().state();
        let block = BlockId::new(block);
        let mut sessions = state.sessions.iter();
        let block = sessions.find_map(|session| session.block(&block))?;
        let host = block.host_id.clone()?;
        if state.server.as_ref()?.host_id.as_ref() == Some(&host) {
            return None;
        }
        let clients: Vec<_> = lock(&self.0).iter().filter_map(Weak::upgrade).collect();
        let vouched = clients
            .iter()
            .filter(|client| client.vouched.load(Ordering::Relaxed));
        let mut ways = vouched.filter_map(|client| {
            client.link().ok()?;
            let state = client.model().state();
            let is_there = state.server.as_ref()?.host_id.as_ref() == Some(&host);
            is_there.then(|| client.dialer.way()).flatten()
        });
        let way = ways.next()?;
        // Two hosts with one id: nothing says which one it is.
        ways.next().is_none().then_some(way)
    }
}
