//! The output of a terminal, over its own connection.

mod decoder;
pub(crate) mod frames;
mod paste;
pub(crate) mod readers;
mod snapshot;
mod stream;
pub(crate) mod ticket;

use std::sync::Arc;

use bytes::Bytes;
use tokio::sync::mpsc;

use crate::ids::*;
use crate::rex::Rex;
use crate::shared::lock;
use crate::{Error, Result};
use readers::{Door, Readers};

/// How many parts wait for a slow reader, each 64 KiB at most. After that the socket is not
/// read, and the server waits too.
const QUEUE: usize = 64;

/// A part of a terminal's stream, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum TerminalOutput {
    /// A picture of the whole terminal, in Ghostty's snapshot format. Always comes first, and
    /// again when the stream had to start over: then it replaces everything before it.
    Snapshot(Bytes),
    /// What the program wrote.
    Bytes(Bytes),
    /// Resize the terminal here, before the bytes that follow.
    Resize(StreamSize),
    /// The default colors from here on. A color that is left out is the built-in one.
    Theme(StreamTheme),
    /// The program ended. The screen stays.
    Exited { code: i64 },
    /// The connection was lost. Keep the screen: the stream goes on by itself.
    Reconnecting,
    /// The stream goes on where it stopped. Nothing is missing.
    Resumed,
    /// The last part. `None`: the block was closed. `Error::Closed`: `Rex::close` was called.
    Ended(Option<Error>),
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
pub struct StreamSize {
    pub cols: u16,
    pub rows: u16,
    /// 0 when the server does not know it.
    #[serde(default)]
    pub cell_width_px: u32,
    #[serde(default)]
    pub cell_height_px: u32,
    pub owner: Option<ClientId>,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
pub struct StreamTheme {
    pub foreground: Option<String>,
    pub background: Option<String>,
    pub cursor: Option<String>,
    #[serde(default, deserialize_with = "crate::view::or_default")]
    pub palette: Vec<String>,
    pub scheme: Option<String>,
}

/// A terminal's output, for one reader.
pub struct TerminalStream {
    receiver: mpsc::Receiver<TerminalOutput>,
}

impl TerminalStream {
    /// Waits for the next part. Works on any executor. `None` after `Ended`, or
    /// when the last `Rex` was dropped.
    pub async fn recv(&mut self) -> Option<TerminalOutput> {
        self.receiver.recv().await
    }

    /// The same, for a thread of its own.
    pub fn blocking_recv(&mut self) -> Option<TerminalOutput> {
        self.receiver.blocking_recv()
    }

    /// The next part if it is already there: to handle several in one go.
    pub fn try_recv(&mut self) -> Option<TerminalOutput> {
        self.receiver.try_recv().ok()
    }
}

impl Rex {
    /// Streams a terminal. It also works on a block that `split` or `new_window` just returned.
    /// Another stream of the same block makes the first one start over, with a new snapshot.
    pub fn open_terminal(&self, session: &SessionId, block: &BlockId) -> Result<TerminalStream> {
        if *self.shared.closing.borrow() {
            return Err(Error::Closed);
        }
        let (sender, receiver) = mpsc::channel(QUEUE);
        let block = self.known(block);
        // The app may have opened it before the server gave its id.
        let same = |other: &BlockId| self.known(other) == block;
        let mut streams = lock(&self.shared.streams);
        let sender = match streams.find(session, same) {
            Some(door) => door.enter(sender).err(),
            None => Some(sender),
        };
        // Nobody reads this terminal yet, or its stream has just ended.
        if let Some(sender) = sender {
            let door = Arc::new(Door::default());
            streams.add(session.clone(), block.clone(), &door);
            let _ = door.enter(sender);
            let readers = Readers::new(door);
            let stream = stream::run(self.shared.clone(), session.clone(), block, readers);
            self.shared.runtime.spawn(stream);
        }
        Ok(TerminalStream { receiver })
    }
}
