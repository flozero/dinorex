//! Tests against a real Rex server, one of our own for each test.
//!
//! `cargo test -p dinorex-term --test live -- --ignored`

#[allow(dead_code)]
#[path = "../../../rex-client/tests/live/client.rs"]
mod client;
#[allow(dead_code)]
#[path = "../../../rex-client/tests/live/server.rs"]
mod server;

mod images;
mod input;
mod reading;
mod screen;

use std::time::{Duration, Instant};

use dinorex_term::{CursorDefaults, Frame, Terminal};
use rex_client::{BlockId, BlockSpec, SessionId};

use client::Client;
use server::Server;

struct Setup {
    client: Client,
    session: SessionId,
    block: BlockId,
    terminal: Terminal,
    // Dropped last.
    _server: Server,
}

/// A block that runs this shell script, and its terminal.
fn run(script: &str) -> Setup {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    let command = BlockSpec::command(&["sh", "-c", script]);
    let (session, block) = client.session("test", &command);
    let terminal = open(&client, &session, &block);
    Setup {
        client,
        session,
        block,
        terminal,
        _server: server,
    }
}

fn open(client: &Client, session: &SessionId, block: &BlockId) -> Terminal {
    Terminal::open(&client.rex, session, block, CursorDefaults::default()).unwrap()
}

impl Setup {
    /// Opens the terminal again: all of it comes from a snapshot.
    fn open_again(&mut self) {
        self.terminal = open(&self.client, &self.session, &self.block);
    }

    #[track_caller]
    fn wait(&self, what: &str, done: impl Fn(&Frame) -> bool) -> Frame {
        let end = Instant::now() + Duration::from_secs(15);
        loop {
            let frame = self.terminal.frame();
            if done(&frame) {
                return Frame::clone(&frame);
            }
            let text = text(&frame);
            assert!(
                Instant::now() < end,
                "waited for {what}: {:?}\n{text}",
                frame.status
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[track_caller]
    fn wait_text(&self, needle: &str) -> Frame {
        self.wait(needle, |frame| text(frame).contains(needle))
    }
}

fn text(frame: &Frame) -> String {
    let mut text = String::new();
    for line in &frame.lines {
        text.push_str(&line.row.text);
        text.push('\n');
    }
    text
}
