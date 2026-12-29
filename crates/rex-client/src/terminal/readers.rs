//! The server gives a client one stream for each terminal. Several readers share it.

use std::sync::{Arc, Mutex, Weak};

use futures_util::future::join_all;
use tokio::sync::{Notify, mpsc};

use super::TerminalOutput;
use crate::ids::{BlockId, SessionId};
use crate::shared::lock;

pub(crate) type Reader = mpsc::Sender<TerminalOutput>;

/// Where new readers of a stream wait for it.
#[derive(Debug)]
pub(crate) struct Door {
    /// `None` once the stream is over.
    waiting: Mutex<Option<Vec<Reader>>>,
    bell: Notify,
}

impl Default for Door {
    fn default() -> Self {
        Door {
            waiting: Mutex::new(Some(Vec::new())),
            bell: Notify::new(),
        }
    }
}

impl Door {
    /// Adds a reader to the stream, or gives it back when the stream is over.
    pub fn enter(&self, reader: Reader) -> Result<(), Reader> {
        match &mut *lock(&self.waiting) {
            Some(waiting) => waiting.push(reader),
            None => return Err(reader),
        }
        self.bell.notify_one();
        Ok(())
    }
}

/// What the stream must do about its readers.
#[derive(Debug, PartialEq)]
pub(super) enum Change {
    /// A new one needs the stream from its start.
    Joined,
    AllLeft,
}

pub(super) struct Readers {
    readers: Vec<Reader>,
    door: Arc<Door>,
}

impl Readers {
    /// The readers that already wait at the door.
    pub fn new(door: Arc<Door>) -> Self {
        let mut readers = Readers {
            readers: Vec::new(),
            door,
        };
        readers.let_in();
        readers
    }

    /// Takes the readers that wait at the door. False when there are none.
    pub fn let_in(&mut self) -> bool {
        let mut waiting = lock(&self.door.waiting);
        let new: Vec<_> = waiting.iter_mut().flat_map(std::mem::take).collect();
        self.readers.extend(new.iter().cloned());
        !new.is_empty()
    }

    /// Closes the door if nobody waits there.
    fn close(&mut self) -> bool {
        let mut waiting = lock(&self.door.waiting);
        if waiting.as_ref().is_some_and(|waiting| !waiting.is_empty()) {
            return false;
        }
        *waiting = None;
        true
    }

    /// Gives a part to every reader. The slowest one sets the pace.
    pub async fn send(&mut self, part: TerminalOutput) {
        for reader in &self.readers {
            // One that has left is found by `change`.
            let _ = reader.send(part.clone()).await;
        }
    }

    /// Waits until a reader comes, or the last one leaves. Then the stream is over.
    pub async fn change(&mut self) -> Change {
        loop {
            if self.let_in() {
                return Change::Joined;
            }
            self.readers.retain(|reader| !reader.is_closed());
            if self.readers.is_empty() && self.close() {
                return Change::AllLeft;
            }
            let left = join_all(self.readers.iter().map(Reader::closed));
            tokio::select! {
                _ = left => {}
                () = self.door.bell.notified() => {}
            }
        }
    }

    /// The last part, also for the ones that have just come.
    pub async fn finish(mut self, part: TerminalOutput) {
        while !self.close() {
            self.let_in();
        }
        self.send(part).await;
    }
}

/// The streams that go on now.
#[derive(Debug, Default)]
pub(crate) struct Streams(Vec<Stream>);

#[derive(Debug)]
struct Stream {
    session: SessionId,
    block: BlockId,
    door: Weak<Door>,
}

impl Streams {
    /// The door of the stream of this block. `same` compares two names of a block. The server
    /// ends the stream of a block that goes to another session.
    pub fn find(
        &mut self,
        session: &SessionId,
        same: impl Fn(&BlockId) -> bool,
    ) -> Option<Arc<Door>> {
        self.0.retain(|stream| stream.door.strong_count() > 0);
        let is_it = |stream: &&Stream| stream.session == *session && same(&stream.block);
        let mut streams = self.0.iter().filter(is_it);
        streams.find_map(|stream| stream.door.upgrade())
    }

    pub fn add(&mut self, session: SessionId, block: BlockId, door: &Arc<Door>) {
        self.0.push(Stream {
            session,
            block,
            door: Arc::downgrade(door),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn every_reader_gets_the_output_until_the_last_one_leaves() {
        let door = Arc::new(Door::default());
        let (first, mut one) = mpsc::channel(4);
        let (second, mut two) = mpsc::channel(4);
        door.enter(first).unwrap();
        let mut readers = Readers::new(door.clone());
        door.enter(second).unwrap();
        assert_eq!(readers.change().await, Change::Joined);
        readers.send(TerminalOutput::Resumed).await;
        assert_eq!(one.recv().await, Some(TerminalOutput::Resumed));
        assert_eq!(two.recv().await, Some(TerminalOutput::Resumed));
        drop(one);
        readers.send(TerminalOutput::Resumed).await;
        assert_eq!(two.recv().await, Some(TerminalOutput::Resumed));
        drop(two);
        assert_eq!(readers.change().await, Change::AllLeft);
        let (late, _) = mpsc::channel(4);
        assert!(door.enter(late).is_err());
    }

    #[tokio::test]
    async fn a_late_reader_hears_the_end() {
        let door = Arc::new(Door::default());
        let readers = Readers::new(door.clone());
        let (late, mut reader) = mpsc::channel(4);
        door.enter(late).unwrap();
        readers.finish(TerminalOutput::Ended(None)).await;
        assert_eq!(reader.recv().await, Some(TerminalOutput::Ended(None)));
        assert_eq!(reader.recv().await, None);
    }
}
