//! A copy on its way: how far it is, and how to stop it.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Condvar, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::timeout;

use crate::rex::{Reply, Rex};
use crate::shared::{Shared, lock};
use crate::{Error, Result};

/// How far a copy is. The totals are 0 until the files are counted.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CopyProgress {
    pub bytes: u64,
    pub total_bytes: u64,
    /// Files, folders and links.
    pub files: u64,
    pub total_files: u64,
}

impl CopyProgress {
    /// Between 0 and 1. `None` while the size is not known.
    pub fn fraction(&self) -> Option<f32> {
        let (done, total) = match self.total_bytes {
            0 => (self.files, self.total_files),
            total => (self.bytes, total),
        };
        // A file that grows can pass its size.
        (total > 0).then(|| (done as f64 / total as f64).min(1.0) as f32)
    }
}

/// A copy. It is a future for any executor, and gives the result. The copy goes on if this is
/// dropped: only [`TransferControl::cancel`] stops it.
pub struct Transfer<T> {
    reply: Reply<T>,
    control: TransferControl,
}

/// Follows a copy, and can stop it. Cheap to clone.
#[derive(Clone)]
pub struct TransferControl {
    progress: watch::Receiver<CopyProgress>,
    cancel: Arc<watch::Sender<bool>>,
}

impl<T> Transfer<T> {
    pub fn control(&self) -> TransferControl {
        self.control.clone()
    }

    /// Waits for the result on this thread. Do not call it on the thread that draws.
    pub fn wait(self) -> Result<T> {
        self.reply.wait()
    }

    /// Waits this long at most, then stops the copy.
    pub(crate) async fn within(self, limit: Duration, method: &str) -> Result<T> {
        let control = self.control();
        let result = timeout(limit, self).await;
        result.unwrap_or_else(|_| {
            control.cancel();
            Err(Error::Timeout {
                method: method.into(),
            })
        })
    }
}

impl<T> Future for Transfer<T> {
    type Output = Result<T>;

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.reply).poll(context)
    }
}

impl TransferControl {
    pub fn progress(&self) -> CopyProgress {
        *self.progress.borrow()
    }

    /// Waits for the next progress. It changes many times a second: draw it once per frame at
    /// most. `None` when the copy is over.
    pub async fn changed(&mut self) -> Option<CopyProgress> {
        self.progress.changed().await.ok()?;
        Some(*self.progress.borrow_and_update())
    }

    /// Stops the copy, which then gives [`Error::Cancelled`]. No part of a file stays on either
    /// side.
    pub fn cancel(&self) {
        self.cancel.send_replace(true);
    }
}

/// Counts what a copy does, for its [`TransferControl`].
#[derive(Clone)]
pub(crate) struct Meter {
    progress: Arc<watch::Sender<CopyProgress>>,
    cancelled: watch::Receiver<bool>,
}

impl Meter {
    pub fn add_total(&self, bytes: u64, files: u64) {
        self.progress.send_modify(|progress| {
            // The server says the numbers.
            progress.total_bytes = progress.total_bytes.saturating_add(bytes);
            progress.total_files = progress.total_files.saturating_add(files);
        });
    }

    pub fn add(&self, bytes: u64, files: u64) {
        self.progress.send_modify(|progress| {
            progress.bytes += bytes;
            progress.files += files;
        });
    }

    /// For the work done on a thread of its own, which nothing else stops.
    pub fn check(&self) -> Result<()> {
        // The sender goes away with the last control: the copy goes on then.
        match *self.cancelled.borrow() {
            true => Err(Error::Cancelled),
            false => Ok(()),
        }
    }
}

/// The copies that write on this computer, and what stops them before the client leaves.
#[derive(Default)]
pub(crate) struct Copies {
    leaving: watch::Sender<bool>,
    writing: Mutex<usize>,
    done: Condvar,
}

/// A copy that has something to remove when it is stopped.
pub(crate) struct Writing(Arc<Copies>);

impl Copies {
    pub fn enter(self: &Arc<Self>) -> Writing {
        *lock(&self.writing) += 1;
        Writing(self.clone())
    }

    pub fn stop(&self) {
        self.leaving.send_replace(true);
    }

    /// Waits this long at most until the stopped copies left nothing behind.
    pub fn wait(&self, limit: Duration) {
        let is_busy = |writing: &mut usize| *writing > 0;
        let writing = lock(&self.writing);
        let _ = self.done.wait_timeout_while(writing, limit, is_busy);
    }
}

impl Drop for Writing {
    fn drop(&mut self) {
        *lock(&self.0.writing) -= 1;
        self.0.done.notify_all();
    }
}

impl Rex {
    /// Runs a copy. When it is cancelled, `work` is dropped where it is.
    pub(crate) fn transfer<T, W>(
        &self,
        work: impl FnOnce(Arc<Shared>, Meter) -> W + Send + 'static,
    ) -> Transfer<T>
    where
        T: Send + 'static,
        W: Future<Output = Result<T>> + Send + 'static,
    {
        let (progress, follow) = watch::channel(CopyProgress::default());
        let (cancel, cancelled) = watch::channel(false);
        let meter = Meter {
            progress: Arc::new(progress),
            cancelled: cancelled.clone(),
        };
        let work = work(self.shared.clone(), meter);
        let leaving = self.shared.transfers.leaving.subscribe();
        Transfer {
            reply: self.spawn(stoppable(work, cancelled, leaving)),
            control: TransferControl {
                progress: follow,
                cancel: Arc::new(cancel),
            },
        }
    }
}

async fn stoppable<T>(
    work: impl Future<Output = Result<T>>,
    cancelled: watch::Receiver<bool>,
    leaving: watch::Receiver<bool>,
) -> Result<T> {
    let is_cancelled = cancelled.clone();
    let is_leaving = leaving.clone();
    tokio::select! {
        // Its thread sees a cancel too, and can end first with an error of its own.
        result = work => result.map_err(|error| {
            if *is_cancelled.borrow() {
                Error::Cancelled
            } else if *is_leaving.borrow() {
                Error::Closed
            } else {
                error
            }
        }),
        _ = until(cancelled) => Err(Error::Cancelled),
        _ = until(leaving) => Err(Error::Closed),
    }
}

async fn until(mut stopped: watch::Receiver<bool>) {
    if stopped.wait_for(|stopped| *stopped).await.is_err() {
        std::future::pending().await
    }
}

#[cfg(test)]
pub(crate) fn test_meter() -> (Meter, watch::Receiver<CopyProgress>, watch::Sender<bool>) {
    let (progress, follow) = watch::channel(CopyProgress::default());
    let (cancel, cancelled) = watch::channel(false);
    let progress = Arc::new(progress);
    (
        Meter {
            progress,
            cancelled,
        },
        follow,
        cancel,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fraction_counts_files_when_they_are_empty() {
        let mut progress = CopyProgress::default();
        assert_eq!(progress.fraction(), None);
        (progress.files, progress.total_files) = (1, 4);
        assert_eq!(progress.fraction(), Some(0.25));
        (progress.bytes, progress.total_bytes) = (30, 20);
        assert_eq!(progress.fraction(), Some(1.0));
    }

    #[tokio::test(start_paused = true)]
    async fn a_copy_that_takes_too_long_is_stopped() {
        let (reply, answer) = tokio::sync::oneshot::channel::<Result<()>>();
        let (_, progress, cancel) = test_meter();
        let stopped = cancel.subscribe();
        let copy = Transfer {
            reply: Reply::new(answer),
            control: TransferControl {
                progress,
                cancel: Arc::new(cancel),
            },
        };
        let result = copy.within(Duration::from_secs(30), "drop").await;
        let method = "drop".into();
        assert_eq!(result, Err(Error::Timeout { method }));
        assert!(*stopped.borrow());
        drop(reply);
    }

    #[tokio::test]
    async fn a_stopped_copy_says_why_it_stopped() {
        let (yes, no) = (watch::Sender::new(true), watch::Sender::new(false));
        // The thread that reads the files sees the cancel too, and can end first.
        let work = async || Err::<(), _>(Error::ConnectionLost);
        for _ in 0..100 {
            let ended = stoppable(work(), yes.subscribe(), no.subscribe()).await;
            assert_eq!(ended, Err(Error::Cancelled));
            let ended = stoppable(work(), no.subscribe(), yes.subscribe()).await;
            assert_eq!(ended, Err(Error::Closed));
        }
        let ended = stoppable(work(), no.subscribe(), no.subscribe()).await;
        assert_eq!(ended, Err(Error::ConnectionLost));
        // It was complete before the cancel.
        let ended = stoppable(async { Ok(1) }, yes.subscribe(), no.subscribe()).await;
        assert!(matches!(ended, Ok(1) | Err(Error::Cancelled)));
    }

    #[test]
    fn leaving_waits_for_what_is_being_removed() {
        let copies = Arc::new(Copies::default());
        let writing = copies.enter();
        let removing = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            drop(writing);
        });
        let start = std::time::Instant::now();
        copies.wait(Duration::from_secs(10));
        assert!(start.elapsed() >= Duration::from_millis(50));
        assert!(start.elapsed() < Duration::from_secs(5));
        removing.join().unwrap();
        copies.wait(Duration::ZERO);
    }
}
