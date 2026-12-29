//! Requests that only make sense together, such as the ones that carry a tab into another.
//!
//! After a refusal the next ones do not leave, and the ones that repair do.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::Result;
use crate::ids::SessionId;
use crate::outbox::Task;
use crate::rex::Rex;
use crate::shared::Shared;

/// The place of a request in its chain.
#[derive(Clone)]
pub(crate) struct Step {
    chain: Arc<Chain>,
    leaves: Leaves,
}

pub(crate) struct Chain {
    /// The sessions it changes. They are not settled before its end.
    sessions: Vec<SessionId>,
    broken: AtomicBool,
    /// A request got no answer in time: the server can still do it after the end.
    unsure: AtomicBool,
}

#[derive(Clone, Copy, PartialEq)]
enum Leaves {
    WhileWhole,
    Always,
    OnceBroken,
}

impl Step {
    pub fn leaves(&self) -> bool {
        let broken = self.chain.broken.load(Ordering::Relaxed);
        match self.leaves {
            Leaves::WhileWhole => !broken,
            Leaves::Always => true,
            Leaves::OnceBroken => broken,
        }
    }

    /// This request was not done. What cleans up or repairs does not decide for the others.
    pub fn failed(&self) {
        if self.leaves == Leaves::WhileWhole {
            self.chain.broken.store(true, Ordering::Relaxed);
        }
    }

    pub fn had_no_answer(&self) {
        self.chain.unsure.store(true, Ordering::Relaxed);
    }

    pub fn is_repair(&self) -> bool {
        self.leaves == Leaves::OnceBroken
    }
}

impl Chain {
    /// Everything was answered, the repairs too.
    pub fn end(&self, shared: &Shared) {
        // After a request without an answer, nobody knows what the sessions will have.
        if !self.unsure.load(Ordering::Relaxed) {
            shared.edit(|model| model.let_go(&self.sessions));
        }
    }
}

impl Rex {
    /// Runs `steps` with a client whose requests stop at the first refusal. Each one waits for
    /// the answer to the one before.
    pub(crate) fn chained<T>(
        &self,
        sessions: [&SessionId; 2],
        steps: impl FnOnce(&Rex) -> Result<T>,
    ) -> Result<T> {
        let chain = Arc::new(Chain {
            sessions: sessions.map(Clone::clone).to_vec(),
            broken: AtomicBool::new(false),
            unsure: AtomicBool::new(false),
        });
        self.shared.edit(|model| model.hold(&chain.sessions));
        let result = steps(&self.linked(&chain, Leaves::WhileWhole));
        if result.is_err() {
            chain.broken.store(true, Ordering::Relaxed);
        }
        // It fails only when the client is closed.
        let _ = self.shared.outbox.send(Task::EndChain(chain));
        result
    }

    /// For a request of the chain that leaves even after a refusal.
    pub(crate) fn anyway(&self) -> Rex {
        self.in_same_chain(Leaves::Always)
    }

    /// For the requests that put things back after a refusal. They show nothing in advance.
    pub(crate) fn repair(&self) -> Rex {
        self.in_same_chain(Leaves::OnceBroken)
    }

    fn in_same_chain(&self, leaves: Leaves) -> Rex {
        match &self.chain {
            Some(step) => self.linked(&step.chain, leaves),
            None => self.clone(),
        }
    }

    fn linked(&self, chain: &Arc<Chain>, leaves: Leaves) -> Rex {
        let mut rex = self.clone();
        let chain = chain.clone();
        rex.chain = Some(Step { chain, leaves });
        rex
    }
}
