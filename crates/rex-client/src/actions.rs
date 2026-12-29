//! What the user does. Each action shows its result in `Rex::state` at once, then asks the
//! server. If the server refuses, the change goes away and `Update::Failed` says why.

mod arrange;
mod carry;
mod close;
mod create;
mod float;
mod focus;
mod label;
mod terminal;

use std::sync::Arc;

use serde_json::Value;

use crate::change::Change;
use crate::ids::*;
use crate::outbox::Op;
use crate::rex::Rex;
use crate::view::Session;
use crate::{Error, Result};

impl Rex {
    fn op(&self, method: &'static str, payload: Value) -> Op {
        let mut op = Op::new(self.shared.next_op(), method, payload);
        op.hold = self.chain.is_some();
        op.chain = self.chain.clone();
        op
    }

    fn act(
        &self,
        session: &SessionId,
        change: Option<Change>,
        method: &'static str,
        payload: Value,
    ) -> Result<()> {
        self.act_op(session, change, self.op(method, payload))
    }

    /// For a method the server does not keep in order: the next request waits for the answer.
    fn act_held(
        &self,
        session: &SessionId,
        change: Option<Change>,
        method: &'static str,
        payload: Value,
    ) -> Result<()> {
        let mut op = self.op(method, payload);
        op.hold = true;
        self.act_op(session, change, op)
    }

    fn act_op(&self, session: &SessionId, change: Option<Change>, op: Op) -> Result<()> {
        let change = change.filter(|_| op.shows());
        self.shared.act(session, op, |model, id| {
            if let Some(change) = change {
                model.change(session, id, change);
            }
        })
    }

    /// For what a drag changes: of the requests with this key, only the newest one waits for the
    /// answer to the one before.
    fn act_latest(&self, session: &SessionId, change: Change, key: String, mut op: Op) {
        op.session = Some(session.clone());
        self.shared
            .edit(|model| model.change(session, op.id, change));
        self.shared.latest.send(&self.shared, key, op);
    }

    fn session(&self, id: &SessionId) -> Result<Arc<Session>> {
        let session = self.state().session(id).cloned();
        session.ok_or(Error::Unknown("session"))
    }

    /// The session, once these ids are the ones it has. In one step: the answer with the server's
    /// ids can come at any time.
    fn session_with(&self, id: &SessionId, ids: &mut [&mut Arc<str>]) -> Result<Arc<Session>> {
        let model = self.shared.model();
        for id in ids {
            model.names.fix(id);
        }
        let session = model.state().session(id).cloned();
        session.ok_or(Error::Unknown("session"))
    }

    /// The server's id of a block, if it has one already.
    pub(crate) fn known(&self, block: &BlockId) -> BlockId {
        let mut block = block.clone();
        self.shared.model().names.fix(&mut block.0);
        block
    }

    fn our_id(&self) -> Option<ClientId> {
        let state = self.state();
        Some(state.server.as_ref()?.client_id.clone())
    }
}
