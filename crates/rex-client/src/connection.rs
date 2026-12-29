//! Keeps the control connection open.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tokio::sync::watch;
use tokio::time::{Instant, sleep};

use crate::backoff::Backoff;
use crate::catalog;
use crate::control::{self, Control, Events};
use crate::hello::{Hello, Secret};
use crate::ids::*;
use crate::known_hosts;
use crate::news::handle_events;
use crate::rex::Options;
use crate::shared::{Link, Shared, Update, lock};
use crate::state::ConnectionState;
use crate::sync::start;
use crate::{Error, Result};

/// Connects, serves the connection until it is lost, waits, and starts again.
/// `closing` changes once, when the client must close.
pub(crate) async fn run(shared: Arc<Shared>, options: Options, mut closing: watch::Receiver<bool>) {
    let mut session = Serving {
        shared: shared.clone(),
        token: None,
        backoff: Backoff::new(options.waits),
        options,
        owned: Vec::new(),
    };
    while !*closing.borrow_and_update() {
        let error = session.serve(&mut closing).await;
        shared.link.send_replace(None);
        session.owned = owned_blocks(&shared);
        let wait = match error {
            Error::Closed => break,
            error if error.needs_user() => {
                log::warn!("not connected: {error}");
                lose_connection(&shared, ConnectionState::Failed(error));
                Duration::MAX
            }
            error => {
                let wait = session.backoff.next();
                log::info!("not connected: {error}. Next attempt in {wait:?}");
                let attempt = session.backoff.attempts();
                lose_connection(&shared, ConnectionState::Reconnecting { attempt, error });
                wait
            }
        };
        tokio::select! {
            _ = sleep(wait) => {}
            _ = shared.retry.notified() => {
                let state = shared.model().state();
                if let ConnectionState::Failed(_) = state.connection {
                    set_connection(&shared, ConnectionState::Connecting);
                }
            }
            _ = closing.changed() => break,
        }
    }
    lose_connection(&shared, ConnectionState::Closed);
    shared.dialer.hang_up().await;
}

/// In one step: nobody must see the changes go away while the state still says connected.
fn lose_connection(shared: &Shared, state: ConnectionState) {
    shared.edit(|model| {
        model.set_connection(state);
        model.disconnected();
    });
    shared.changed();
}

fn set_connection(shared: &Shared, state: ConnectionState) {
    shared.model().set_connection(state);
    shared.changed();
}

/// What goes from one connection to the next.
struct Serving {
    shared: Arc<Shared>,
    options: Options,
    token: Option<Secret>,
    backoff: Backoff,
    /// The blocks we owned when the connection was lost.
    owned: Vec<(SessionId, BlockId)>,
}

impl Serving {
    /// Makes one connection and handles its events. Returns why it ended.
    async fn serve(&mut self, closing: &mut watch::Receiver<bool>) -> Error {
        let opened = tokio::select! {
            opened = self.open() => opened,
            _ = closing.changed() => return Error::Closed,
        };
        let (control, mut events) = match opened {
            Ok(opened) => opened,
            Err(error) => return error,
        };
        let start = Instant::now();
        let end = tokio::select! {
            _ = handle_events(&self.shared, &mut events) => Error::ConnectionLost,
            _ = closing.changed() => {
                // The channel ends once the socket is closed.
                control.close();
                while events.recv().await.is_some() {}
                Error::Closed
            }
        };
        let is_here = self.options.same_computer;
        self.backoff.connected_for(start.elapsed(), is_here);
        end
    }

    async fn open(&mut self) -> Result<(Control, Events)> {
        let hello = Hello {
            name: self.options.name.clone(),
            version: self.options.version.clone(),
            api_revision: Some(self.options.api_revision),
            token: self.token.clone(),
        };
        let shared = &self.shared;
        let (control, welcome, events) = control::connect(shared, &hello).await?;
        let mut resumed = false;
        if let Some(client) = &welcome.client {
            self.token = Some(client.reconnect_token.clone());
            resumed = client.resumed;
        }
        let instance_id = start(shared, &control, &welcome).await;
        if let Err(Error::OtherServer { .. }) = instance_id {
            // It is no good for the server that the app expects.
            self.token = None;
        }
        let instance_id = instance_id?;
        let link = Link {
            control: control.clone(),
            instance_id,
        };
        shared.link.send_replace(Some(link.clone()));
        if !resumed {
            claim_again(shared, &self.owned);
        }
        send_wishes(shared);
        set_connection(shared, ConnectionState::Connected);
        catalog::refresh(shared, link.clone());
        known_hosts::refresh(shared, link);
        shared.update(Update::TailscaleChanged);
        Ok((control, events))
    }
}

/// The blocks that follow this client's size.
fn owned_blocks(shared: &Shared) -> Vec<(SessionId, BlockId)> {
    let state = shared.model().state();
    let mut owned = Vec::new();
    for session in &state.sessions {
        for block in session.blocks() {
            if state.owns(&block.id) {
                owned.push((session.id.clone(), block.id.clone()));
            }
        }
    }
    owned
}

/// A restarted server forgets its clients: asks again for the blocks this one owned. `request`
/// leaves alone a block that another device took meanwhile.
fn claim_again(shared: &Shared, owned: &[(SessionId, BlockId)]) {
    let Ok(link) = shared.link() else {
        return;
    };
    for (session, block) in owned {
        let request = json!({"session_id": session, "block_ids": [block], "mode": "request"});
        let _ = link.control.send("session.own_block", &request);
    }
}

/// Asks again for the sizes and themes this client wants. The server may have forgotten them, or
/// the last ones may have been lost with the connection.
fn send_wishes(shared: &Arc<Shared>) {
    let state = shared.model().state();
    let wishes = lock(&shared.wishes).clone();
    for (block, wish) in wishes {
        let Some(session) = state.session_of(&block) else {
            continue;
        };
        if let Some(size) = wish.size {
            shared.send_size(&session.id, &block, size);
        }
        if let Some(theme) = &wish.theme {
            shared.send_theme(&session.id, &block, theme);
        }
    }
}
