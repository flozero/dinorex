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
//! # Floating windows
//!
//! A [`Window`] is a stack of [`Layer`]s: the tiled layout at the bottom, then floating windows,
//! the front one last. [`Rex::float_block`] and [`Rex::new_floating`] make one, and
//! [`Rex::carry_block`] docks its pane again. Its [`Rect`] is a share of the tab, never past its
//! edges. A minimized layer is still there: draw what [`Window::is_visible`] says.
//!
//! # Files, tunnels, sound
//!
//! Some blocks of Rex have no window: this client is their other end, and makes them when it
//! needs them. A tunnel or a sound stops when its handle is dropped. A copy or a drop goes on: only
//! [`TransferControl::cancel`] and [`Rex::close`] stop it.
//!
//! - **Files**: [`Rex::upload`] and [`Rex::download`] give a [`Transfer`], a future with its
//!   progress and a [`TransferControl`] that cancels it. They never replace a file: the copy gets
//!   another name, such as `a 2.txt`. A copy that fails leaves nothing, and does not start again.
//! - **Drops and large pastes**: [`Rex::drop_on`] gives files, pictures and text to a block. The
//!   server types the paths. [`Rex::drag`] and [`Rex::download_dragged`] go the other way.
//! - **Tunnels**: [`Rex::open_tunnel`] gives a [`Tunnel`], which comes back by itself after a lost
//!   connection.
//! - **Sound**: [`Rex::speaker`] and [`Rex::microphone`]. Opening a microphone takes a
//!   [`UserAgreed`]: make one only after asking. [`State::sound`] says what is open now.
//! - **What the server can make**: [`State::catalog`]. [`BlockType::needs`] says what the app has
//!   to do for a type, and [`Catalog::actions_of`] what a person can do in it.
//! - **Where it can make it**: [`State::known_hosts`] and [`BlockSpec::on_host`].
//!
//! With several clients, give them the same [`Peers`]: the terminals of a block that lives on
//! another host then go straight to it.
//!
//! Set [`Options::same_computer`] to false when the server is on another computer: only then are
//! dropped files copied, and only then is there sound.
//!
//! Try it: `cargo run -p rex-client --example watch`.

mod actions;
mod address;
mod backoff;
mod calls;
mod catalog;
mod chain;
mod change;
mod connection;
mod control;
mod data;
mod dial;
mod edit;
mod error;
mod events;
mod files;
mod hello;
mod helper;
mod ids;
mod input;
mod json;
mod known_hosts;
mod layers;
mod layout;
mod model;
mod news;
mod outbox;
mod peers;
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
mod traffic;
mod transfer;
mod tunnel;
mod view;
mod watchers;
mod way;

pub use address::{Address, AddressError, PluginAddress, SshAddress, WebAddress};
pub use backoff::Waits;
pub use calls::{BlockDetails, CurrentSize, Reopened};
pub use catalog::{BlockAction, BlockType, Catalog, Needs};
pub use dial::{Programs, answer_ssh};
pub use error::{Error, Result};
pub use events::BlockEvent;
pub use files::{Cell, Downloaded, DragItem, Dropped, Entry, Folder, FolderStatus, Uploaded};
pub use hello::Secret;
pub use ids::*;
pub use input::{Input, Key, KeyAction, Mods, Mouse, MouseAction, MouseButton, Pixel, Wheel};
pub use known_hosts::KnownHost;
pub use layout::{Anchor, Place, Toward};
pub use peers::Peers;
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
pub use traffic::{Exchange, Traffic, exchanges};
pub use transfer::{CopyProgress, Transfer, TransferControl};
pub use tunnel::{Listen, Route, Target, Tunnel, TunnelFollower, TunnelPhase, TunnelState};
pub use view::{
    Availability, Block, Content, Direction, Layer, Node, Rect, SHELL_FLAVOR, Session, Side, Split,
    TERMINAL_CREATOR, Window,
};
pub use way::{Question, QuestionKind, WayState};
