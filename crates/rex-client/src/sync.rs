//! Reads sessions, views and statuses into the model.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::json;

use crate::calls::parse;
use crate::control::Control;
use crate::events::SessionInfo;
use crate::hello::Welcome;
use crate::ids::*;
use crate::model::Model;
use crate::shared::{Shared, block_payload, lock};
use crate::state::Server;
use crate::status::Part;
use crate::terminal::ticket;
use crate::view::{Session, or_default};
use crate::{Error, Result};

#[derive(Deserialize)]
struct Bootstrap {
    client_id: ClientId,
    server_status: ServerStatus,
    attach_all: SessionList,
    #[serde(default, deserialize_with = "or_default")]
    attached_sessions: Vec<Attached>,
    #[serde(default, deserialize_with = "or_default")]
    data_tickets: Vec<ticket::Given>,
}

#[derive(Deserialize)]
struct ServerStatus {
    #[serde(default)]
    instance_id: String,
    host_id: Option<String>,
}

#[derive(Deserialize)]
struct SessionList {
    #[serde(default, deserialize_with = "or_default")]
    sessions: Vec<SessionInfo>,
}

#[derive(Deserialize)]
struct Attached {
    view: Session,
}

/// Reads every session and attaches to it. Returns which run of the server this is. Events that arrive meanwhile wait in their channel:
/// they are applied after, and one that is already in the views changes nothing.
pub(crate) async fn start(
    shared: &Arc<Shared>,
    control: &Control,
    welcome: &Welcome,
) -> Result<String> {
    let list = control.call("session.list", &json!({})).await?.payload;
    let list = parse::<SessionList>("session.list", list)?;
    let ids: Vec<&SessionId> = list.sessions.iter().map(|info| &info.session_id).collect();
    let arguments = json!({
        "event_scope": "session",
        "attach_session_ids": ids,
        "data_tickets": ticket::wanted(),
    });
    let answer = control.call("session.bootstrap", &arguments).await?;
    let bootstrap = parse::<Bootstrap>("session.bootstrap", answer.payload)?;

    let host_id = bootstrap.server_status.host_id;
    let claimed = host_id.as_deref().unwrap_or_default();
    if lock(&shared.expects)
        .as_ref()
        .is_some_and(|id| id != claimed)
    {
        return Err(Error::OtherServer {
            host_id: claimed.to_owned(),
        });
    }
    lock(&shared.tickets).replace(bootstrap.data_tickets);
    let instance_id = bootstrap.server_status.instance_id;
    let server = Server {
        client_id: bootstrap.client_id,
        host_id,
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
        model.keep_shown_blocks();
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

/// Attaches to a session: that brings its view, and its events from then on.
pub(crate) fn attach(shared: &Arc<Shared>, control: &Control, session: SessionId) {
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

/// Reads the sessions again, in case one was missed. Events keep them right in normal times.
pub(crate) async fn read_again(shared: &Arc<Shared>, control: &Control) {
    let list = control.call("session.list", &json!({})).await;
    match list.and_then(|answer| parse::<SessionList>("session.list", answer.payload)) {
        Ok(list) => {
            for info in list.sessions {
                shared.model().add_session(&info.session_id);
                attach(shared, control, info.session_id);
            }
        }
        Err(error) => log::info!("could not read the sessions: {error}"),
    }
}

fn read_statuses(shared: &Arc<Shared>, control: &Control, view: Session) {
    for block in view.blocks() {
        if block.is_terminal() {
            read_status(shared, control, &view.id, &block.id);
        }
    }
}

/// Reads the title, folder, program and reported status. After that, events keep them right.
pub(crate) fn read_status(
    shared: &Arc<Shared>,
    control: &Control,
    session: &SessionId,
    block: &BlockId,
) {
    let shared = shared.clone();
    let control = control.clone();
    let session = session.clone();
    let block = block.clone();
    shared.runtime.clone().spawn(async move {
        for part in Part::ALL {
            let payload = block_payload(&session, &block, part.method(), json!({}));
            // A block without this method has nothing to say about it.
            let Ok(answer) = control.call("block.method", &payload).await else {
                continue;
            };
            let read =
                |model: &mut Model| model.read_status(&block, part, answer.seq, &answer.payload);
            if shared.edit(read) {
                shared.changed();
            }
        }
    });
}

pub(crate) async fn read_view(shared: &Shared, session: &SessionId) -> Result<()> {
    const METHOD: &str = "session.view";
    let answer = shared
        .call(METHOD, &json!({ "session_id": session }))
        .await?;
    let view = parse::<Session>(METHOD, answer.payload)?;
    shared.edit(|model| model.set_view(view));
    Ok(())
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
            if let Err(error) = read_view(&shared, &session).await {
                log::info!("could not read a session: {error}");
                shared.model().view_failed(&session);
                return;
            }
            // More changes came while the view was on its way.
            if !shared.model().start_refresh(&session) {
                return;
            }
        }
    });
}
