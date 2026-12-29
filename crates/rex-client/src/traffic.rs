//! What goes to the servers and what comes back, counted for the whole app. Only for diagnostics:
//! nothing depends on it.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::{Error, Result};

/// How many requests are remembered.
const LAST: usize = 100;

static RECEIVED: AtomicU64 = AtomicU64::new(0);
static EVENTS: AtomicU64 = AtomicU64::new(0);
static REQUESTS: AtomicU64 = AtomicU64::new(0);
static FAILED: AtomicU64 = AtomicU64::new(0);
static EXCHANGES: Mutex<VecDeque<Exchange>> = Mutex::new(VecDeque::new());

/// A request that has ended.
#[derive(Clone, Debug)]
pub struct Exchange {
    pub method: String,
    pub ended: Instant,
    pub took: Duration,
    /// Why it failed. Without what the server says: it can name files.
    pub error: Option<String>,
}

/// The totals since the start of the app.
#[derive(Clone, Copy, Debug, Default)]
pub struct Traffic {
    /// Bytes of answers, events and terminals.
    pub received: u64,
    pub events: u64,
    pub requests: u64,
    pub failed: u64,
}

impl Traffic {
    pub fn now() -> Self {
        let read = |count: &AtomicU64| count.load(Ordering::Relaxed);
        Traffic {
            received: read(&RECEIVED),
            events: read(&EVENTS),
            requests: read(&REQUESTS),
            failed: read(&FAILED),
        }
    }
}

/// The last requests, the newest first.
pub fn exchanges() -> Vec<Exchange> {
    let exchanges = EXCHANGES.lock().unwrap_or_else(PoisonError::into_inner);
    exchanges.iter().rev().cloned().collect()
}

pub(crate) fn received(bytes: usize) {
    RECEIVED.fetch_add(bytes as u64, Ordering::Relaxed);
}

pub(crate) fn event() {
    EVENTS.fetch_add(1, Ordering::Relaxed);
}

pub(crate) fn ended<T>(method: &str, sent: Instant, result: &Result<T>) {
    REQUESTS.fetch_add(1, Ordering::Relaxed);
    let error = result.as_ref().err().map(|error| match error {
        Error::Server { code, .. } => code.clone(),
        Error::Timeout { .. } => "no answer in time".to_owned(),
        _ => "connection lost".to_owned(),
    });
    if error.is_some() {
        FAILED.fetch_add(1, Ordering::Relaxed);
    }
    let mut exchanges = EXCHANGES.lock().unwrap_or_else(PoisonError::into_inner);
    if exchanges.len() == LAST {
        exchanges.pop_front();
    }
    exchanges.push_back(Exchange {
        method: method.to_owned(),
        ended: Instant::now(),
        took: sent.elapsed(),
        error,
    });
}
