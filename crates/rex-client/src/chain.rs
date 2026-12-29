//! Requests that only make sense together, such as the ones that carry a tab into another.
//!
//! After a refusal the next ones do not leave, and the ones that repair do.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::rex::Rex;

/// The place of a request in its chain.
#[derive(Clone)]
pub(crate) struct Step {
    broken: Arc<AtomicBool>,
    leaves: Leaves,
}

#[derive(Clone, Copy, PartialEq)]
enum Leaves {
    WhileWhole,
    Always,
    OnceBroken,
}

impl Step {
    pub fn leaves(&self) -> bool {
        let broken = self.broken.load(Ordering::Relaxed);
        match self.leaves {
            Leaves::WhileWhole => !broken,
            Leaves::Always => true,
            Leaves::OnceBroken => broken,
        }
    }

    /// The server refused this request.
    pub fn cut(&self) {
        self.broken.store(true, Ordering::Relaxed);
    }

    pub fn is_repair(&self) -> bool {
        self.leaves == Leaves::OnceBroken
    }
}

impl Rex {
    /// The same client, for requests that stop at the first refusal. Each one waits for the
    /// answer to the one before.
    pub(crate) fn chained(&self) -> Rex {
        self.linked(Arc::default(), Leaves::WhileWhole)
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
        let step = self.chain.as_ref();
        let broken = step.map(|step| step.broken.clone()).unwrap_or_default();
        self.linked(broken, leaves)
    }

    fn linked(&self, broken: Arc<AtomicBool>, leaves: Leaves) -> Rex {
        let mut rex = self.clone();
        rex.chain = Some(Step { broken, leaves });
        rex
    }
}
