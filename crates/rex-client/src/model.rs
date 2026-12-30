//! Keeps the state in step with the server.
//!
//! Each session has the last view the server sent and the changes the server has not confirmed.
//! What the app sees is the view with the changes applied on top. A change goes away when a view
//! with its revision arrives, or when the server refuses it.

use std::borrow::Borrow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde_json::Value;

use crate::catalog::Catalog;
use crate::change::{Change, Names};
use crate::events::SessionInfo;
use crate::ids::*;
use crate::known_hosts::KnownHost;
use crate::sound::SoundInUse;
use crate::state::{ConnectionState, Server, State};
use crate::status::{Part, Tracked};
use crate::view::Session;
use crate::way::WayState;

/// How many focused blocks are remembered for each session.
const HISTORY: usize = 64;

/// Names one request, and the changes it makes.
pub(crate) type OpId = u64;

#[derive(Default)]
pub(crate) struct Model {
    /// In the order of the server.
    sessions: Vec<Entry>,
    /// The moves of sessions the server has not answered, oldest first.
    moves: Vec<Move>,
    blocks: HashMap<BlockId, Tracked>,
    pub names: Names,
    /// The run of the server that the catalog is from.
    catalog_of: String,
    /// How many times the known hosts were asked.
    known_hosts_asked: u64,
    state: Arc<State>,
}

struct Entry {
    id: SessionId,
    /// The last view of the server. `None` until the first one.
    base: Option<Session>,
    pending: Vec<Pending>,
    /// The view with the pending changes.
    shown: Option<Arc<Session>>,
    /// The focused blocks, oldest first.
    recent: Vec<BlockId>,
    /// The newest revision the server spoke of.
    newest: u64,
    /// One `session.view` at a time.
    refreshing: bool,
    /// Something changed that has no revision.
    stale: bool,
    /// Being closed by this client.
    closing: Option<OpId>,
    /// How many chains of requests still change it, or put back what they changed.
    chains: usize,
}

struct Move {
    op: OpId,
    session: SessionId,
    before: Option<SessionId>,
}

impl Move {
    fn apply<T: Borrow<Entry>>(&self, sessions: &mut Vec<T>) {
        move_before(sessions, &self.session, self.before.as_ref());
    }
}

/// Moves a session just before another one, or to the end.
fn move_before<T: Borrow<Entry>>(
    sessions: &mut Vec<T>,
    id: &SessionId,
    before: Option<&SessionId>,
) {
    let place =
        |sessions: &[T], id: &SessionId| sessions.iter().position(|entry| entry.borrow().id == *id);
    let Some(from) = place(sessions, id) else {
        return;
    };
    let entry = sessions.remove(from);
    let to = before.and_then(|before| place(sessions, before));
    sessions.insert(to.unwrap_or(sessions.len()), entry);
}

struct Pending {
    op: OpId,
    change: Change,
    /// The revision that has the change, once the server answered.
    done_at: Option<u64>,
}

impl Entry {
    fn new(id: SessionId) -> Self {
        Entry {
            id,
            base: None,
            pending: Vec::new(),
            shown: None,
            recent: Vec::new(),
            newest: 0,
            refreshing: false,
            stale: false,
            closing: None,
            chains: 0,
        }
    }

    fn rebuild(&mut self) {
        let Some(base) = &self.base else {
            return;
        };
        let mut session = base.clone();
        let is_behind = self.newest > base.revision;
        session.settled = self.pending.is_empty() && self.chains == 0 && !is_behind;
        for pending in &self.pending {
            pending.change.apply(&mut session, &self.recent);
        }
        self.remember_focus(&session);
        if self.shown.as_deref() != Some(&session) {
            self.shown = Some(Arc::new(session));
        }
    }

    fn remember_focus(&mut self, session: &Session) {
        if self.shown.is_none() {
            for window in &session.windows {
                self.recent.extend(window.focused_block.clone());
            }
        }
        let focused = session
            .active()
            .and_then(|window| window.focused_block.as_ref());
        if let Some(focused) = focused
            && self.recent.last() != Some(focused)
        {
            self.recent.retain(|block| block != focused);
            self.recent.push(focused.clone());
        }
        if self.recent.len() > HISTORY {
            self.recent.remove(0);
        }
    }

    fn revision(&self) -> u64 {
        self.base.as_ref().map_or(0, |view| view.revision)
    }
}

impl Model {
    pub fn state(&self) -> Arc<State> {
        self.state.clone()
    }

    /// Makes the state again from the parts. True when it changed.
    pub fn publish(&mut self) -> bool {
        let mut entries: Vec<&Entry> = self.sessions.iter().collect();
        for change in &self.moves {
            change.apply(&mut entries);
        }
        let mut sessions = Vec::new();
        for entry in entries {
            if entry.closing.is_none() {
                sessions.extend(entry.shown.clone());
            }
        }
        // `rebuild` keeps the same `Arc` when nothing changed, so there is no need to look inside.
        let old = &self.state.sessions;
        let same = sessions.len() == old.len()
            && sessions
                .iter()
                .zip(old)
                .all(|(new, old)| Arc::ptr_eq(new, old));
        if same {
            return false;
        }
        self.state_mut().sessions = sessions;
        true
    }

    fn state_mut(&mut self) -> &mut State {
        Arc::make_mut(&mut self.state)
    }

    pub fn set_connection(&mut self, connection: ConnectionState) {
        self.state_mut().connection = connection;
    }

    pub fn edit_way(&mut self, edit: impl FnOnce(&mut WayState)) {
        edit(&mut self.state_mut().way);
    }

    /// Takes the types of blocks of this run of the server. Returns false when it knows newer ones.
    pub fn set_catalog(&mut self, instance_id: &str, catalog: Catalog) -> bool {
        if self.catalog_of == instance_id && !catalog.is_after(&self.state.catalog) {
            return false;
        }
        self.catalog_of = instance_id.to_owned();
        self.state_mut().catalog = Arc::new(catalog);
        true
    }

    /// The number of this question, for its answer.
    pub fn ask_known_hosts(&mut self) -> u64 {
        self.known_hosts_asked += 1;
        self.known_hosts_asked
    }

    /// Whether the list is another one. Only the answer to the last question counts: the others can
    /// come after it, and be older.
    pub fn set_known_hosts(&mut self, question: u64, hosts: Vec<KnownHost>) -> bool {
        if question != self.known_hosts_asked || *self.state.known_hosts == *hosts {
            return false;
        }
        self.state_mut().known_hosts = hosts.into();
        true
    }

    pub fn set_sound<T>(&mut self, change: impl FnOnce(&mut SoundInUse) -> T) -> T {
        change(&mut self.state_mut().sound)
    }

    fn entry(&mut self, id: &SessionId) -> Option<&mut Entry> {
        self.sessions.iter_mut().find(|entry| entry.id == *id)
    }

    /// The focused blocks of a session, oldest first.
    pub fn recent(&mut self, session: &SessionId) -> Vec<BlockId> {
        self.entry(session)
            .map(|entry| entry.recent.clone())
            .unwrap_or_default()
    }

    // The connection.

    /// Takes the sessions of a new connection, in order. Keeps what is shown of each.
    pub fn connected(&mut self, server: Server, sessions: Vec<SessionInfo>) {
        let mut old = std::mem::take(&mut self.sessions);
        for info in sessions {
            let at = old.iter().position(|entry| entry.id == info.session_id);
            let mut entry = match at {
                Some(at) => old.swap_remove(at),
                None => Entry::new(info.session_id),
            };
            entry.refreshing = false;
            entry.closing = None;
            self.sessions.push(entry);
        }
        for tracked in self.blocks.values_mut() {
            tracked.reconnected();
        }
        let blocks: Vec<BlockId> = self.blocks.keys().cloned().collect();
        for block in &blocks {
            self.publish_block(block);
        }
        self.state_mut().server = Some(Arc::new(server));
    }

    /// Forgets the changes that will get no answer. What creates something is asked again.
    pub fn disconnected(&mut self) {
        for entry in &mut self.sessions {
            entry.pending.retain(|pending| pending.change.creates());
            entry.rebuild();
        }
        self.moves.clear();
        self.publish();
    }

    // Sessions.

    /// False when the session is already there.
    pub fn add_session(&mut self, id: &SessionId) -> bool {
        if self.entry(id).is_some() {
            return false;
        }
        self.sessions.push(Entry::new(id.clone()));
        true
    }

    pub fn remove_session(&mut self, id: &SessionId) {
        if let Some(at) = self.sessions.iter().position(|entry| entry.id == *id) {
            let entry = self.sessions.remove(at);
            for block in entry.base.iter().flat_map(Session::blocks) {
                self.blocks.remove(&block.id);
                Arc::make_mut(&mut self.state).blocks.remove(&block.id);
            }
        }
    }

    /// The server moved a session just before another one, or to the end.
    pub fn move_session(&mut self, id: &SessionId, before: Option<&SessionId>) {
        move_before(&mut self.sessions, id, before);
    }

    /// Shows a move the server has not made yet.
    pub fn show_move(&mut self, op: OpId, session: &SessionId, before: Option<&SessionId>) {
        self.moves.push(Move {
            op,
            session: session.clone(),
            before: before.cloned(),
        });
    }

    /// The server accepted the request: if it was a move, it is made.
    pub fn confirm_move(&mut self, op: OpId) {
        if let Some(at) = self.moves.iter().position(|change| change.op == op) {
            self.moves.remove(at).apply(&mut self.sessions);
        }
    }

    /// Hides a session while the server closes it.
    pub fn close_session(&mut self, id: &SessionId, op: OpId) {
        if let Some(entry) = self.entry(id) {
            entry.closing = Some(op);
        }
    }

    // Views.

    /// Notes a revision the server spoke of. `None`: something changed without one.
    pub fn view_changed(&mut self, id: &SessionId, revision: Option<u64>) {
        if let Some(entry) = self.entry(id) {
            match revision {
                Some(revision) => entry.newest = entry.newest.max(revision),
                None => entry.stale = true,
            }
        }
    }

    /// True when the view must be read now. The caller then calls `set_view` or `view_failed`.
    pub fn start_refresh(&mut self, id: &SessionId) -> bool {
        let Some(entry) = self.entry(id) else {
            return false;
        };
        let behind = entry.stale || entry.newest > entry.revision() || entry.base.is_none();
        if entry.refreshing || !behind {
            return false;
        }
        entry.refreshing = true;
        entry.stale = false;
        true
    }

    pub fn view_failed(&mut self, id: &SessionId) {
        if let Some(entry) = self.entry(id) {
            entry.refreshing = false;
            entry.stale = true;
        }
    }

    pub fn set_view(&mut self, view: Session) {
        let Some(entry) = self.entry(&view.id) else {
            return;
        };
        entry.refreshing = false;
        if view.revision < entry.revision() {
            return;
        }
        entry.newest = entry.newest.max(view.revision);
        entry
            .pending
            .retain(|pending| pending.done_at.is_none_or(|at| at > view.revision));
        entry.base = Some(view);
        entry.rebuild();
    }

    // Changes made here.

    /// These sessions are not settled until `let_go`.
    pub fn hold(&mut self, sessions: &[SessionId]) {
        for id in sessions {
            if let Some(entry) = self.entry(id) {
                entry.chains += 1;
                entry.rebuild();
            }
        }
    }

    pub fn let_go(&mut self, sessions: &[SessionId]) {
        for id in sessions {
            if let Some(entry) = self.entry(id) {
                // The session can be newer than the chain.
                entry.chains = entry.chains.saturating_sub(1);
                entry.rebuild();
            }
        }
    }

    pub fn change(&mut self, session: &SessionId, op: OpId, mut change: Change) {
        // The app may still use the id it got before the server's answer.
        change.rename(&self.names);
        if let Some(entry) = self.entry(session) {
            entry.pending.push(Pending {
                op,
                change,
                done_at: None,
            });
            entry.rebuild();
        }
    }

    /// The server accepted the request: this session has its changes from `revision` on.
    pub fn confirm(&mut self, op: OpId, session: &SessionId, revision: u64) {
        let Some(entry) = self.entry(session) else {
            return;
        };
        entry.newest = entry.newest.max(revision);
        for pending in &mut entry.pending {
            if pending.op == op {
                pending.done_at = Some(revision);
            }
        }
        let base = entry.revision();
        entry
            .pending
            .retain(|pending| pending.done_at.is_none_or(|at| at > base));
        entry.rebuild();
    }

    /// The server refused the request, or a newer one replaced it: its changes go away.
    pub fn cancel(&mut self, op: OpId) {
        self.moves.retain(|change| change.op != op);
        for entry in &mut self.sessions {
            if entry.closing == Some(op) {
                entry.closing = None;
            }
            let count = entry.pending.len();
            entry.pending.retain(|pending| pending.op != op);
            if entry.pending.len() != count {
                entry.rebuild();
            }
        }
    }

    /// Notes the server's id for an id made here. `None`: it was not created.
    pub fn name(&mut self, pending: &str, real: Option<&str>) {
        self.names.set(pending, real);
        for entry in &mut self.sessions {
            for change in &mut entry.pending {
                change.change.rename(&self.names);
            }
            for block in &mut entry.recent {
                self.names.fix(&mut block.0);
            }
            entry.rebuild();
        }
    }

    // Blocks.

    pub fn read_status(&mut self, block: &BlockId, part: Part, seq: u64, answer: &Value) -> bool {
        let tracked = self.blocks.entry(block.clone()).or_default();
        tracked.read(part, seq, answer);
        self.publish_block(block)
    }

    /// Applies an event to the block's status. `None` when it is not about the status, else
    /// whether something changed.
    pub fn status_event(
        &mut self,
        block: &BlockId,
        name: &str,
        seq: u64,
        payload: &Value,
    ) -> Option<bool> {
        let tracked = self.blocks.entry(block.clone()).or_default();
        if !tracked.event(name, seq, payload) {
            return None;
        }
        Some(self.publish_block(block))
    }

    fn publish_block(&mut self, block: &BlockId) -> bool {
        let Some(tracked) = self.blocks.get(block) else {
            return false;
        };
        if self.state.blocks.get(block).map(|status| &**status) == Some(&tracked.status) {
            return false;
        }
        let status = Arc::new(tracked.status.clone());
        self.state_mut().blocks.insert(block.clone(), status);
        true
    }

    /// Forgets the blocks that closed while the client was not connected.
    pub fn keep_shown_blocks(&mut self) {
        let views = self.sessions.iter().filter_map(|entry| entry.base.as_ref());
        let shown: HashSet<&BlockId> = views.flat_map(Session::blocks).map(|b| &b.id).collect();
        self.blocks.retain(|block, _| shown.contains(block));
        let state = Arc::make_mut(&mut self.state);
        state.blocks.retain(|block, _| shown.contains(block));
    }

    pub fn remove_block(&mut self, block: &BlockId) {
        self.blocks.remove(block);
        self.state_mut().blocks.remove(block);
    }
}

#[cfg(test)]
mod tests;
