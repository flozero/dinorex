//! Lists the sessions of the server and prints the output of a terminal.
//!
//! `cargo run -p rex-client --example watch [BLOCK] [SOCKET]`
//!
//! Without a block, it takes the focused one of the first session. It only reads: it does not
//! take the terminal's size. The server is `$REX_SOCK`, or the usual one.

use std::io::Write;
use std::path::PathBuf;

use rex_client::{
    BlockId, ConnectionState, Error, Options, Rex, State, TerminalOutput, Update, Updates,
};

fn main() -> Result<(), Error> {
    let mut args = std::env::args().skip(1);
    let block = args.next().map(|id| BlockId::new(&id));
    let mut options = Options {
        name: "watch".into(),
        ..Options::default()
    };
    if let Some(socket) = args.next() {
        options.address = PathBuf::from(socket).into();
    }

    let (rex, mut updates) = Rex::start(options)?;
    wait_connected(&rex, &mut updates)?;
    let state = rex.state();
    list(&state);

    let block = block.or_else(|| state.sessions.first()?.active()?.focused_block.clone());
    let Some(block) = block else {
        println!("no terminal to show");
        return Ok(());
    };
    let session = state.session_of(&block).ok_or(Error::Unknown("block"))?;
    let mut terminal = rex.open_terminal(&session.id, &block)?;
    let mut stdout = std::io::stdout();
    while let Some(output) = terminal.blocking_recv() {
        match output {
            TerminalOutput::Bytes(bytes) => {
                stdout.write_all(&bytes)?;
                stdout.flush()?;
            }
            TerminalOutput::Snapshot(data) => println!("[snapshot of {} bytes]", data.len()),
            other => println!("[{other:?}]"),
        }
    }
    Ok(())
}

fn wait_connected(rex: &Rex, updates: &mut Updates) -> Result<(), Error> {
    while let Some(update) = updates.blocking_recv() {
        if update != Update::Changed {
            continue;
        }
        match &rex.state().connection {
            ConnectionState::Connected => return Ok(()),
            ConnectionState::Reconnecting { error, .. } | ConnectionState::Failed(error) => {
                return Err(error.clone());
            }
            _ => {}
        }
    }
    Err(Error::Closed)
}

fn list(state: &State) {
    for session in &state.sessions {
        println!("{} ({})", session.label, session.id);
        for window in &session.windows {
            println!("  {}", window.label);
            for block in window.blocks() {
                let status = state.blocks.get(&block.id);
                let title = status.map_or("", |status| status.title.as_str());
                println!("    {} {} {title}", block.id, block.label);
            }
        }
    }
}
