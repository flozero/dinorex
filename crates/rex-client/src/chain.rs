//! Requests that only make sense together, such as the ones that carry a tab into another.
//!
//! After a refusal the next ones do not leave, and the ones that repair do. Those get there even if
//! the connection was lost meanwhile: nothing must stay halfway.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::Result;
use crate::control::Pending;
use crate::ids::SessionId;
use crate::outbox::{Op, Task};
use crate::rex::Rex;
use crate::shared::{Link, Shared, lock};
use crate::sync::read_view;

/// The place of a request in its chain.
#[derive(Clone)]
pub(crate) struct Step {
    chain: Arc<Chain>,
    leaves: Leaves,
    /// For a request that waits for the end of the chain: its place in `Chain::repairs`.
    group: Option<usize>,
}

pub(crate) struct Chain {
    /// The sessions it changes. They are not settled before its end.
    sessions: Vec<SessionId>,
    link: Link,
    broken: AtomicBool,
    /// One group for each step that can be undone. The last step is undone first.
    repairs: Mutex<Vec<Vec<Op>>>,
    /// The requests that got no answer in time: the server can still do them after the end.
    late: Mutex<Vec<Pending>>,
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
        if !self.cleans() {
            self.chain.broken.store(true, Ordering::Relaxed);
        }
    }

    pub fn had_no_answer(&self, request: Pending) {
        lock(&self.chain.late).push(request);
    }

    pub fn is_repair(&self) -> bool {
        self.leaves == Leaves::OnceBroken
    }

    /// Whether it repairs, or takes away what only served to carry. Twice does no harm.
    pub fn cleans(&self) -> bool {
        self.leaves != Leaves::WhileWhole
    }

    /// The connection the chain began on.
    pub fn link(&self) -> Link {
        self.chain.link.clone()
    }
}

/// Keeps a request that must wait for the end of its chain, and gives back any other.
pub(crate) fn put_off(op: Op) -> Option<Op> {
    let step = op.chain.clone();
    let Some((chain, group)) = step.and_then(|step| Some((step.chain, step.group?))) else {
        return Some(op);
    };
    lock(&chain.repairs)[group].push(op);
    None
}

impl Chain {
    /// Everything was answered, the repairs too.
    pub fn end(self: Arc<Self>, shared: &Arc<Shared>) {
        let late = std::mem::take(&mut *lock(&self.late));
        if late.is_empty() {
            return shared.edit(|model| model.let_go(&self.sessions));
        }
        // Nobody knows what the sessions will have, until the server answers or the connection
        // ends: it drops what it still does for a client that leaves.
        let shared = shared.clone();
        shared.runtime.clone().spawn(async move {
            for mut request in late {
                let _ = request.end().await;
            }
            for session in &self.sessions {
                // Without it, the next connection brings the view.
                let _ = read_view(&shared, session).await;
            }
            shared.edit(|model| model.let_go(&self.sessions));
        });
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
            link: self.shared.link()?,
            broken: AtomicBool::new(false),
            repairs: Mutex::default(),
            late: Mutex::default(),
        });
        self.shared.edit(|model| model.hold(&chain.sessions));
        let result = steps(&self.linked(&chain, Leaves::WhileWhole, None));
        if result.is_err() {
            chain.broken.store(true, Ordering::Relaxed);
        }
        let repairs = std::mem::take(&mut *lock(&chain.repairs));
        let repairs = repairs.into_iter().rev().flatten();
        let mut tasks: Vec<_> = repairs.map(|op| Task::Send(Box::new(op))).collect();
        tasks.push(Task::EndChain(chain));
        for task in tasks {
            // It fails only when the client is closed.
            let _ = self.shared.outbox.send(task);
        }
        result
    }

    /// For a request of the chain that leaves even after a refusal.
    pub(crate) fn anyway(&self) -> Rex {
        match &self.chain {
            Some(step) => self.linked(&step.chain, Leaves::Always, step.group),
            None => self.clone(),
        }
    }

    /// For the requests that undo one step after a refusal, at the end of the chain. They show
    /// nothing in advance.
    pub(crate) fn repair(&self) -> Rex {
        let Some(Step { chain, .. }) = &self.chain else {
            return self.clone();
        };
        let mut repairs = lock(&chain.repairs);
        repairs.push(Vec::new());
        self.linked(chain, Leaves::OnceBroken, Some(repairs.len() - 1))
    }

    fn linked(&self, chain: &Arc<Chain>, leaves: Leaves, group: Option<usize>) -> Rex {
        let mut rex = self.clone();
        let chain = chain.clone();
        rex.chain = Some(Step {
            chain,
            leaves,
            group,
        });
        rex
    }
}
