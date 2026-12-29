//! Keeps the control connection open and the model up to date.

use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::time::sleep;

use crate::backoff::Backoff;
use crate::control::{self, Control, Events, Numbered};
use crate::events::{self, Copy, Event, SessionInfo};
use crate::hello::{Hello, Secret, Welcome};
use crate::ids::*;
use crate::rex::Options;
use crate::shared::{Link, Shared, Update, lock};
use crate::state::{ConnectionState, Server};
use crate::status::Part;
use crate::view::{Session, or_default};
use crate::{BlockEvent, Error, Result};

/// Connects, serves the connection until it is lost, waits, and starts again.
pub(crate) async fn run(shared: Arc<Shared>, options: Options) {
    let mut session = Serving {
        shared: shared.clone(),
        options,
        token: None,
        backoff: Backoff::default(),
        owned: Vec::new(),
    };
    let mut closing = shared.closing.subscribe();
    loop {
        let error = session.serve(&mut closing).await;
        shared.link.send_replace(None);
        session.owned = owned_blocks(&shared);
        shared.edit(|model| model.disconnected());
        let wait = match error {
            Error::Closed => break,
            Error::Incompatible(_) | Error::WrongUser => {
                log::warn!("not connected: {error}");
                set_connection(&shared, ConnectionState::Failed(error));
                Duration::MAX
            }
            error => {
                let wait = session.backoff.next();
                log::info!("not connected: {error}. Next attempt in {wait:?}");
                let attempt = session.backoff.attempts();
                set_connection(&shared, ConnectionState::Reconnecting { attempt, error });
                wait
            }
        };
        tokio::select! {
            _ = sleep(wait) => {}
            _ = shared.retry.notified() => {}
            _ = closing.changed() => break,
        }
    }
    set_connection(&shared, ConnectionState::Closed);
}

fn set_connection(shared: &Shared, state: ConnectionState) {
    shared.model().set_connection(state);
    shared.changed();
}

/// What goes from one connection to the next.
struct Serving {
    shared: Arc<Shared>,
    options: Options,
    token: Option<Secret>,
    backoff: Backoff,
    /// The blocks we owned when the connection was lost.
    owned: Vec<(SessionId, BlockId)>,
}

impl Serving {
    /// Makes one connection and handles its events. Returns why it ended.
    async fn serve(&mut self, closing: &mut watch::Receiver<bool>) -> Error {
        let opened = tokio::select! {
            opened = self.open() => opened,
            _ = closing.changed() => return Error::Closed,
        };
        let (control, mut events) = match opened {
            Ok(opened) => opened,
            Err(error) => return error,
        };
        tokio::select! {
            _ = handle_events(&self.shared, &mut events) => Error::ConnectionLost,
            _ = closing.changed() => {
                // The channel ends once the socket is closed.
                control.close();
                while events.recv().await.is_some() {}
                Error::Closed
            }
        }
    }

    async fn open(&mut self) -> Result<(Control, Events)> {
        let hello = Hello {
            name: self.options.name.clone(),
            version: self.options.version.clone(),
            api_revision: Some(self.options.api_revision),
            token: self.token.clone(),
        };
        let shared = &self.shared;
        let (control, welcome, events) = control::connect(&shared.socket, &hello).await?;
        let mut resumed = false;
        if let Some(client) = &welcome.client {
            self.token = Some(client.reconnect_token.clone());
            resumed = client.resumed;
        }
        let instance_id = start(shared, &control, &welcome).await?;
        shared.link.send_replace(Some(Link {
            control: control.clone(),
            instance_id,
        }));
        self.backoff.reset();
        if !resumed {
            ask_again(shared, &self.owned);
        }
        set_connection(shared, ConnectionState::Connected);
        Ok((control, events))
    }
}

/// The blocks that follow this client's size.
fn owned_blocks(shared: &Shared) -> Vec<(SessionId, BlockId)> {
    let state = shared.model().state();
    let mut owned = Vec::new();
    for session in &state.sessions {
        for block in session.blocks() {
            if state.owns(&block.id) {
                owned.push((session.id.clone(), block.id.clone()));
            }
        }
    }
    owned
}

/// A restarted server forgets its clients: asks again for the blocks this one owned, and for the
/// sizes and themes it wanted. `request` leaves alone a block that another device took meanwhile.
fn ask_again(shared: &Arc<Shared>, owned: &[(SessionId, BlockId)]) {
    let Ok(link) = shared.link() else {
        return;
    };
    for (session, block) in owned {
        let request = json!({"session_id": session, "block_ids": [block], "mode": "request"});
        let _ = link.control.send("session.own_block", &request);
    }
    let state = shared.model().state();
    let wishes = lock(&shared.wishes).clone();
    for (block, wish) in wishes {
        let Some(session) = state.session_of(&block) else {
            continue;
        };
        if let Some(size) = wish.size {
            shared.send_size(&session.id, &block, size);
        }
        if let Some(theme) = &wish.theme {
            shared.send_theme(&session.id, &block, theme);
        }
    }
}

#[derive(Deserialize)]
struct Bootstrap {
    client_id: ClientId,
    server_status: ServerStatus,
    attach_all: SessionList,
    #[serde(default, deserialize_with = "or_default")]
    attached_sessions: Vec<Attached>,
}

#[derive(Deserialize)]
struct ServerStatus {
    #[serde(default)]
    instance_id: String,
    host_id: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct SessionList {
    #[serde(default, deserialize_with = "or_default")]
    pub sessions: Vec<SessionInfo>,
}

#[derive(Deserialize)]
struct Attached {
    view: Session,
}

/// Reads every session and attaches to it. Returns which run of the server this is. Events that arrive meanwhile wait in their channel:
/// they are applied after, and one that is already in the views changes nothing.
async fn start(shared: &Arc<Shared>, control: &Control, welcome: &Welcome) -> Result<String> {
    let list = control.call("session.list", &json!({})).await?.payload;
    let list = parse::<SessionList>("session.list", list)?;
    let ids: Vec<&SessionId> = list.sessions.iter().map(|info| &info.session_id).collect();
    let arguments = json!({"event_scope": "session", "attach_session_ids": ids});
    let answer = control.call("session.bootstrap", &arguments).await?;
    let bootstrap = parse::<Bootstrap>("session.bootstrap", answer.payload)?;

    let instance_id = bootstrap.server_status.instance_id;
    let server = Server {
        client_id: bootstrap.client_id,
        host_id: bootstrap.server_status.host_id,
        instance_id: instance_id.clone(),
        api_revision: welcome.api_revision,
    };
    let mut unattached = Vec::new();
    for info in &bootstrap.attach_all.sessions {
        let mut attached = bootstrap.attached_sessions.iter();
        if !attached.any(|session| session.view.id == info.session_id) {
            unattached.push(info.session_id.clone());
        }
    }
    let views: Vec<Session> = bootstrap
        .attached_sessions
        .into_iter()
        .map(|attached| attached.view)
        .collect();
    shared.edit(|model| {
        model.connected(server, bootstrap.attach_all.sessions);
        for view in &views {
            model.set_view(view.clone());
        }
    });
    for view in views {
        read_statuses(shared, control, view);
    }
    // Created between the two calls.
    for session in unattached {
        attach(shared, control, session);
    }
    Ok(instance_id)
}

pub(crate) fn parse<T: for<'de> Deserialize<'de>>(method: &str, payload: Value) -> Result<T> {
    T::deserialize(payload).map_err(|_| Error::BadAnswer {
        method: method.to_owned(),
    })
}

/// Attaches to a session: that brings its view, and its events from then on.
fn attach(shared: &Arc<Shared>, control: &Control, session: SessionId) {
    let shared = shared.clone();
    let control = control.clone();
    shared.runtime.clone().spawn(async move {
        let arguments = json!({ "session_id": session });
        let result = control.call("session.attach", &arguments).await;
        let view = result.and_then(|answer| parse::<Attached>("session.attach", answer.payload));
        match view {
            Ok(Attached { view }) => {
                shared.edit(|model| model.set_view(view.clone()));
                read_statuses(&shared, &control, view);
                refresh(&shared, &session);
            }
            // Often a session that was closed at once.
            Err(error) => log::info!("could not attach to a session: {error}"),
        }
    });
}

fn read_statuses(shared: &Arc<Shared>, control: &Control, view: Session) {
    for block in view.blocks() {
        if block.is_terminal() {
            read_status(shared, control, &view.id, &block.id);
        }
    }
}

/// Reads the title, folder, program and reported status. After that, events keep them right.
fn read_status(shared: &Arc<Shared>, control: &Control, session: &SessionId, block: &BlockId) {
    let shared = shared.clone();
    let control = control.clone();
    let session = session.clone();
    let block = block.clone();
    shared.runtime.clone().spawn(async move {
        for part in Part::ALL {
            let payload = crate::shared::block_payload(&session, &block, part.method(), json!({}));
            // A block without this method has nothing to say about it.
            let Ok(answer) = control.call("block.method", &payload).await else {
                continue;
            };
            let read = |model: &mut crate::model::Model| {
                model.read_status(&block, part, answer.seq, &answer.payload)
            };
            if shared.edit(read) {
                shared.changed();
            }
        }
    });
}

/// Reads the session's view again if the server has a newer one.
pub(crate) fn refresh(shared: &Arc<Shared>, session: &SessionId) {
    if !shared.model().start_refresh(session) {
        return;
    }
    let shared = shared.clone();
    let session = session.clone();
    shared.runtime.clone().spawn(async move {
        loop {
            let arguments = json!({ "session_id": session });
            let result = shared.call("session.view", &arguments).await;
            match result.and_then(|answer| parse::<Session>("session.view", answer.payload)) {
                Ok(view) => shared.edit(|model| model.set_view(view)),
                Err(error) => {
                    log::info!("could not read a session: {error}");
                    shared.model().view_failed(&session);
                    return;
                }
            }
            // More changes came while the view was on its way.
            if !shared.model().start_refresh(&session) {
                return;
            }
        }
    });
}

async fn handle_events(shared: &Arc<Shared>, events: &mut Events) {
    while let Some(Numbered { seq, event }) = events.recv().await {
        if let Some(event) = events::parse(event) {
            handle_event(shared, seq, event);
        }
    }
}

fn handle_event(shared: &Arc<Shared>, seq: u64, event: Event) {
    match event {
        Event::SessionCreated(info) => {
            let session = info.session_id;
            if shared.model().add_session(&session)
                && let Ok(link) = shared.link()
            {
                attach(shared, &link.control, session);
            }
        }
        Event::SessionDestroyed(session) => shared.edit(|model| model.remove_session(&session)),
        Event::SessionMoved { session, before } => {
            shared.edit(|model| model.move_session(&session, before.as_ref()));
        }
        Event::ViewChanged { session, revision } => {
            shared.model().view_changed(&session, Some(revision));
            refresh(shared, &session);
        }
        Event::ViewStale(session) => {
            shared.model().view_changed(&session, None);
            refresh(shared, &session);
        }
        Event::BlockCreated { session, block } => {
            // A block that comes from another session already has a status to read.
            if let Ok(link) = shared.link() {
                read_status(shared, &link.control, &session, &block);
            }
        }
        Event::BlockClosed(block) => {
            shared.model().remove_block(&block);
            lock(&shared.wishes).remove(&block);
        }
        Event::Block {
            session,
            block,
            name,
            payload,
        } => {
            let status = shared.model().status_event(&block, &name, seq, &payload);
            match status {
                Some(true) => shared.changed(),
                Some(false) => {}
                None => block_event(shared, session, block, name, payload),
            }
        }
        Event::Asked { call_id } => {
            // Lets the other apps answer instead of making the server wait for this one.
            let refusal = json!({
                "call_id": call_id,
                "error": {"code": "not_supported", "message": "not supported yet"},
            });
            if let Ok(link) = shared.link() {
                let _ = link.control.send("client.reply", &refusal);
            }
        }
    }
}

fn block_event(
    shared: &Arc<Shared>,
    session: SessionId,
    block: BlockId,
    name: String,
    payload: Value,
) {
    let (copy, event): (_, fn(String) -> BlockEvent) = match name.as_str() {
        "clipboard_written" => (events::copy(&payload, "clipboard_read"), BlockEvent::Copied),
        "selection_copied" => (events::copy(&payload, "blob_read"), BlockEvent::Selected),
        // The size comes in the terminal's stream, at the right place.
        "size_changed" => return,
        _ => {
            let event = events::block_event(name, payload);
            shared.update(Update::Block {
                session,
                block,
                event,
            });
            return;
        }
    };
    match copy {
        None => {}
        Some(Copy::Text(text)) => shared.update(Update::Block {
            session,
            block,
            event: event(text),
        }),
        Some(Copy::Fetch(method, id)) => {
            let shared = shared.clone();
            shared.runtime.clone().spawn(async move {
                match read_blob(&shared, &session, &block, method, id).await {
                    Ok(text) => shared.update(Update::Block {
                        session,
                        block,
                        event: event(text),
                    }),
                    Err(error) => log::warn!("could not read a large copy: {error}"),
                }
            });
        }
    }
}

/// Reads a text that was too large for an event, part by part.
async fn read_blob(
    shared: &Shared,
    session: &SessionId,
    block: &BlockId,
    method: &str,
    id: u64,
) -> Result<String> {
    #[derive(Deserialize)]
    struct Part {
        data: String,
        eof: bool,
    }
    const PART_BYTES: usize = 512 * 1024;
    let mut text = String::new();
    loop {
        let args = json!({"id": id, "offset": text.len(), "max_bytes": PART_BYTES});
        let answer = shared.call_block(session, block, method, args).await?;
        let part: Part = parse(method, answer.payload)?;
        text.push_str(&part.data);
        if part.eof || part.data.is_empty() {
            return Ok(text);
        }
    }
}
