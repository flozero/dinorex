//! Tests against a real Rex server, one of our own for each test.
//!
//! `cargo test -p rex-client --test live -- --ignored`

mod carry;
mod catalog;
mod client;
mod files;
mod floating;
mod folder;
mod identity;
mod input;
mod known_hosts;
mod panes;
mod peers;
mod plugin;
mod reconnect;
mod server;
mod sessions;
mod sound;
mod ssh;
mod terminal;
mod tunnel;
mod web;
