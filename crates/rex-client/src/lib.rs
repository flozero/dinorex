//! A client for the Rex terminal server. No drawing here: this crate keeps the connection, a
//! live picture of the sessions, and the output of each terminal.
//!
//! ```no_run
//! use rex_client::{Options, Rex, TerminalOutput, Update};
//!
//! # async fn demo() -> rex_client::Result<()> {
//! let (rex, mut updates) = Rex::start(Options::default())?;
//! while let Some(update) = updates.recv().await {
//!     if update == Update::Changed && rex.state().is_connected() {
//!         break;
//!     }
//! }
//! let state = rex.state();
//! let session = &state.sessions[0];
//! let block = session.blocks().next().unwrap();
//! let mut terminal = rex.open_terminal(&session.id, &block.id)?;
//! while let Some(output) = terminal.recv().await {
//!     if let TerminalOutput::Bytes(bytes) = output {
//!         println!("{} bytes", bytes.len());
//!     }
//! }
//! # Ok(())
//! # }
//! ```
//!
//! # How to use it from a GPUI app
//!
//! The client has its own threads. Nothing here needs a tokio runtime, and only `Reply::wait`,
//! the `blocking_…` functions and `Rex::close` can block. So:
//!
//! - **Draw** from [`Rex::state`]. It is a cheap `Arc`: call it at each frame.
//! - **Refresh** when [`Updates::recv`] gives [`Update::Changed`], in a `cx.spawn` loop.
//! - **Act** with the functions of [`Rex`], such as [`Rex::split`] or [`Rex::focus_block`]. They
//!   return at once, and the next `state()` already shows the result. If the server refuses,
//!   the state goes back and [`Update::Failed`] says why.
//! - **Ask** with the functions that return a [`Reply`], a future for any executor.
//!
//! # Terminals
//!
//! [`Rex::open_terminal`] gives a [`TerminalStream`]: a snapshot, then output, sizes and themes
//! in the right order. Read it on the thread that owns the terminal. If that thread is slow, the
//! queue fills and the server waits, so nothing is lost and memory stays small.
//!
//! The size goes the other way: call [`Rex::own_blocks`] when a pane gets the focus and
//! [`Rex::resize_terminal`] when it changes size, but resize the drawn terminal only on
//! [`TerminalOutput::Resize`].
//!
//! # Lost connections
//!
//! The client connects again by itself, with [`ConnectionState`] in the state. The last sessions
//! stay in it, and actions fail with [`Error::NotConnected`]: typed keys are never kept for
//! later, not even for a new pane. Only new panes and windows are asked again, and a carry such as
//! [`Rex::carry_block`] that was cut halfway goes back to where it began. Streams say
//! [`TerminalOutput::Reconnecting`], then go on where they were, or send a new snapshot. The
//! client asks for its sizes and themes again, and for its blocks if the server was restarted.
//!
//! # Actions, keys and questions
//!
//! `requests.rs` has what the server and the app ask each other: actions of the configuration
//! file and of blocks go out with [`Rex::run_action`], and the server sends
//! [`Update::Perform`] and [`Update::Prompt`], which wait for [`Rex::answer`].
//!
//! # Ids of new panes
//!
//! `split` and `new_window` return before the server knows the pane, with a pending id. It works
//! everywhere an id does, for the whole life of the client. The state shows the real id as soon
//! as it is known, and [`Update::Created`] ties the two together. [`Rex::made_block`] and
//! [`Rex::made_window`] say it too: nothing else tells which new pane is which.
//!
//! Try it: `cargo run -p rex-client --example watch`.

mod actions;
mod backoff;
mod calls;
mod chain;
mod change;
mod connection;
mod control;
mod data;
mod edit;
mod error;
mod events;
mod files;
mod hello;
mod helper;
mod ids;
mod input;
mod json;
mod layout;
mod model;
mod news;
mod outbox;
mod requests;
mod rex;
mod shared;
mod socket;
mod sound;
mod spec;
mod state;
mod status;
mod sync;
mod terminal;
#[cfg(test)]
mod testing;
mod transfer;
mod tunnel;
mod view;
mod watchers;

pub use calls::{BlockDetails, CurrentSize, Reopened};
pub use error::{Error, Result};
pub use events::BlockEvent;
pub use files::{Cell, Downloaded, DragItem, Dropped, Entry, Folder, FolderStatus, Uploaded};
pub use ids::*;
pub use input::{Input, Key, KeyAction, Mods, Mouse, MouseAction, MouseButton, Pixel, Wheel};
pub use layout::{Anchor, Place, Toward};
pub use requests::{
    ActionResult, Asker, AskerInfo, ClientAction, Origin, Perform, Principal, Prompt, PromptItem,
    PromptKind, Refusal,
};
pub use rex::{API_REVISION, Options, Reply, Rex, Updates};
pub use shared::Update;
pub use socket::default_socket;
pub use sound::{Device, Microphone, SoundFollower, SoundInUse, SoundState, Speaker, UserAgreed};
pub use spec::{BlockSpec, NewSplit, TermSize, Theme};
pub use state::{ConnectionState, Server, State};
pub use status::{BlockStatus, Process, Processes, Program, ProgramState, Progress};
pub use terminal::{StreamSize, StreamTheme, TerminalOutput, TerminalStream};
pub use transfer::{CopyProgress, Transfer, TransferControl};
pub use tunnel::{Listen, Route, Target, Tunnel, TunnelFollower, TunnelPhase, TunnelState};
pub use view::{
    Availability, Block, Content, Direction, Layer, Node, Rect, SHELL_FLAVOR, Session, Side, Split,
    TERMINAL_CREATOR, Window,
};
