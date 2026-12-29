//! A copy on its way: how far it is, and how to stop it.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use tokio::sync::watch;

use crate::rex::{Reply, Rex};
use crate::shared::Shared;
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
            progress.total_bytes += bytes;
            progress.total_files += files;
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
        Transfer {
            reply: self.spawn(async move {
                tokio::select! {
                    result = work => result,
                    _ = until(cancelled) => Err(Error::Cancelled),
                }
            }),
            control: TransferControl {
                progress: follow,
                cancel: Arc::new(cancel),
            },
        }
    }
}

async fn until(mut cancelled: watch::Receiver<bool>) {
    if cancelled.wait_for(|cancelled| *cancelled).await.is_err() {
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
}
