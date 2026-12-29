//! The picture of the server that the app draws.

use std::collections::HashMap;
use std::sync::Arc;

use crate::catalog::Catalog;
use crate::ids::*;
use crate::known_hosts::KnownHost;
use crate::sound::SoundInUse;
use crate::status::BlockStatus;
use crate::view::Session;
use crate::way::WayState;

/// Everything known about the server at one moment. Cheap to clone and to keep.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub connection: ConnectionState,
    /// What the user has to know or to answer before the client can connect.
    pub way: WayState,
    pub server: Option<Arc<Server>>,
    /// In the order of the server.
    pub sessions: Vec<Arc<Session>>,
    /// The status of each block that sent one.
    pub blocks: HashMap<BlockId, Arc<BlockStatus>>,
    /// The types of blocks of the server. Empty for a short time after the first connection.
    pub catalog: Arc<Catalog>,
    /// The hosts that the server can reach. Not the ones of the app.
    pub known_hosts: Arc<[KnownHost]>,
    /// The microphone and the speaker of this computer that the client uses now.
    pub sound: SoundInUse,
}

/// While it is not `Connected`, the last sessions stay in the state so the screen can keep them,
/// and every action fails with `Error::NotConnected`.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum ConnectionState {
    /// The first connection is not made yet.
    #[default]
    Connecting,
    Connected,
    /// Trying again on its own. `attempt` starts at 1.
    Reconnecting {
        attempt: u32,
        error: crate::Error,
    },
    /// The client gave up: the server and the app cannot understand each other.
    Failed(crate::Error),
    /// `Rex::close` was called.
    Closed,
}

/// The server this client talks to.
#[derive(Clone, Debug, PartialEq)]
pub struct Server {
    /// This client's id. Blocks whose `owner` is this one follow our size and theme.
    pub client_id: ClientId,
    /// The machine of the server, to compare with a block's `host_id`.
    pub host_id: Option<String>,
    /// Changes each time the server starts.
    pub instance_id: String,
    /// The revision both sides use. 0 with a server from before revisions.
    pub api_revision: u32,
}

impl State {
    pub fn is_connected(&self) -> bool {
        self.connection == ConnectionState::Connected
    }

    pub fn session(&self, id: &SessionId) -> Option<&Arc<Session>> {
        self.sessions.iter().find(|session| session.id == *id)
    }

    /// The session that shows this block.
    pub fn session_of(&self, block: &BlockId) -> Option<&Arc<Session>> {
        self.sessions
            .iter()
            .find(|session| session.block(block).is_some())
    }

    /// True when the block follows our size and theme.
    pub fn owns(&self, block: &BlockId) -> bool {
        let owner = self
            .session_of(block)
            .and_then(|session| session.block(block)?.owner.as_ref());
        match (&self.server, owner) {
            (Some(server), Some(owner)) => server.client_id == *owner,
            _ => false,
        }
    }
}
