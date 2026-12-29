//! A microphone or a speaker of the server, and the sound that flows.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::timeout;

use super::device::{Device, Player, Recorder};
use super::{Kind, SoundFollower, SoundInUse, SoundState, Status, already_open};
use crate::calls::parse;
use crate::data::{Data, Received};
use crate::helper::Helper;
use crate::ids::*;
use crate::rex::Reply;
use crate::shared::{Shared, lock};
use crate::view::or_default;
use crate::{Error, Result};

/// The stream of an audio block.
const SOUND: &str = "audio";
/// How long the server may take to make its device.
const READY_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a goodbye may take.
const END_TIMEOUT: Duration = Duration::from_secs(1);
/// How many parts wait, of 20 ms at most. When there is no more room, sound is lost: late sound
/// is worse.
const QUEUE: usize = 10;

pub(super) struct Line {
    kind: Kind,
    helper: Arc<Helper>,
    state: Arc<watch::Sender<SoundState>>,
    /// Stops the sound that flows, when it goes away or changes.
    stop: watch::Sender<()>,
}

impl Line {
    pub async fn take(shared: Arc<Shared>, session: SessionId, kind: Kind) -> Result<Line> {
        if shared.same_computer {
            // The speaker would hear itself.
            let why = "the programs of this computer already use its sound";
            return Err(Error::Unable(why.into()));
        }
        let helper = match find(&shared, &session, kind).await? {
            Some(block) => Helper::borrow(&shared, &session, block).await?,
            None => Helper::new(&shared, &session, kind.flavor(), json!({})).await?,
        };
        let mut news = lock(&shared.watchers).watch(&helper.block);
        let mut first = SoundState::default();
        first.read(helper.call("status", json!({})).await?);
        let state = Arc::new(watch::Sender::new(first));
        let told = Arc::downgrade(&state);
        shared.runtime.spawn(async move {
            while let Some((_, payload)) = news.recv().await {
                let (Some(state), Ok(status)) = (told.upgrade(), Status::deserialize(payload))
                else {
                    continue;
                };
                state.send_modify(|state| state.read(status));
            }
            // The block was closed.
            if let Some(state) = told.upgrade() {
                state.send_modify(|state| (state.ready, state.gone) = (false, true));
            }
        });
        Ok(Line {
            kind,
            helper: Arc::new(helper),
            state,
            stop: watch::Sender::new(()),
        })
    }

    pub fn state(&self) -> SoundState {
        self.state.borrow().clone()
    }

    pub fn follow(&self) -> SoundFollower {
        SoundFollower(self.state.subscribe())
    }

    pub fn close(&self) {
        self.stop.send_replace(());
    }

    pub fn open(&self, device: Device) -> Reply<()> {
        let (kind, helper, state) = (self.kind, self.helper.clone(), self.state.clone());
        let mut stop = self.stop.subscribe();
        let (opened, reply) = oneshot::channel();
        let shared = helper.shared.clone();
        shared.runtime.spawn(async move {
            let mut opened = Some(opened);
            let mut told = || {
                state.send_modify(|state| (state.open, state.last_error) = (true, None));
                if let Some(opened) = opened.take() {
                    let _ = opened.send(Ok(()));
                }
            };
            let flowing = async {
                wait_ready(&state).await?;
                match kind {
                    Kind::Microphone => record(&helper, &device, &mut stop, &mut told).await,
                    Kind::Speaker => play(&helper, &device, &mut stop, &mut told).await,
                }
            };
            let ended = flowing.await;
            match (opened, ended) {
                (Some(opened), ended) => {
                    // It was closed before it was open.
                    let _ = opened.send(ended.and(Err(Error::Cancelled)));
                }
                (None, ended) => state.send_modify(|state| {
                    (state.open, state.last_error) = (false, ended.err());
                }),
            }
        });
        Reply::new(reply)
    }
}

/// The block that the session already has for this.
async fn find(shared: &Shared, session: &SessionId, kind: Kind) -> Result<Option<BlockId>> {
    #[derive(Deserialize)]
    struct List {
        #[serde(default, deserialize_with = "or_default")]
        blocks: Vec<Value>,
    }
    const METHOD: &str = "session.list_blocks";
    let answer = shared
        .call(METHOD, &json!({ "session_id": session }))
        .await?;
    let list: List = parse(METHOD, answer.payload)?;
    let mut blocks = list.blocks.iter();
    let found = blocks.find(|block| block["flavor"] == kind.flavor());
    Ok(found.and_then(|block| block["block_id"].as_str().map(BlockId::new)))
}

async fn wait_ready(state: &watch::Sender<SoundState>) -> Result<()> {
    let mut follow = state.subscribe();
    let ready = follow.wait_for(|state| state.ready || state.gone);
    let ready = timeout(READY_TIMEOUT, ready).await;
    if matches!(ready, Ok(Ok(state)) if state.ready) {
        return Ok(());
    }
    let problem = state.borrow().problem.clone();
    let problem = problem.unwrap_or("the sound of the server is not ready".into());
    Err(Error::Unable(problem))
}

/// Shows in the state of the client that a device is open.
struct Shown<'a>(&'a Shared, Kind);

impl<'a> Shown<'a> {
    fn new(shared: &'a Shared, kind: Kind, session: &SessionId) -> Result<Self> {
        let free = shared.model().set_sound(|sound| {
            let place = place(sound, kind);
            let free = place.is_none();
            place.get_or_insert_with(|| session.clone());
            free
        });
        if !free {
            already_open(kind)?;
        }
        shared.changed();
        Ok(Shown(shared, kind))
    }
}

impl Drop for Shown<'_> {
    fn drop(&mut self) {
        self.0
            .model()
            .set_sound(|sound| *place(sound, self.1) = None);
        self.0.changed();
    }
}

fn place(sound: &mut SoundInUse, kind: Kind) -> &mut Option<SessionId> {
    match kind {
        Kind::Microphone => &mut sound.microphone,
        Kind::Speaker => &mut sound.speaker,
    }
}

async fn connect(helper: &Helper, kind: Kind) -> Result<Data> {
    let (session, block) = (&helper.session, &helper.block);
    Data::open(&helper.shared, session, block, SOUND, kind.protocol()).await
}

/// Sends what this computer hears, until `stop`.
async fn record(
    helper: &Helper,
    device: &Device,
    stop: &mut watch::Receiver<()>,
    opened: &mut impl FnMut(),
) -> Result<()> {
    // Made first, so it goes away last: the state never hides an open microphone.
    let _shown = Shown::new(&helper.shared, Kind::Microphone, &helper.session)?;
    let mut data = connect(helper, Kind::Microphone).await?;
    let mut recorder = Recorder::open(device)?;
    let (sender, mut parts) = mpsc::channel::<Bytes>(QUEUE);
    let recording = async {
        loop {
            let part = recorder.next().await?;
            opened();
            let _ = sender.try_send(part);
        }
    };
    let sending = async {
        loop {
            tokio::select! {
                Some(part) = parts.recv() => data.send(part).await?,
                received = data.next() => if received? == Received::Closed {
                    return Err(Error::Stopped("it closed the microphone".into()));
                },
            }
        }
    };
    let ended: Result<()> = tokio::select! {
        ended = recording => ended,
        ended = sending => ended,
        _ = stop.changed() => Ok(()),
    };
    recorder.close().await;
    if ended.is_ok() {
        let _ = timeout(END_TIMEOUT, data.finish()).await;
    }
    ended
}

/// Plays what the server sends, until `stop`.
async fn play(
    helper: &Helper,
    device: &Device,
    stop: &mut watch::Receiver<()>,
    opened: &mut impl FnMut(),
) -> Result<()> {
    let _shown = Shown::new(&helper.shared, Kind::Speaker, &helper.session)?;
    let mut data = connect(helper, Kind::Speaker).await?;
    let mut player = Player::open(device)?;
    opened();
    let (sender, mut parts) = mpsc::channel::<Bytes>(QUEUE);
    let receiving = async {
        loop {
            match data.next().await? {
                Received::Part(part) => {
                    let _ = sender.try_send(part);
                }
                Received::End => {}
                Received::Closed => {
                    return Err(Error::Stopped("it closed the speaker".into()));
                }
            }
        }
    };
    let playing = async {
        loop {
            let part = tokio::select! {
                Some(part) = parts.recv() => part,
                error = player.ended() => return Err(error),
            };
            player.play(&part).await?;
        }
    };
    let ended: Result<()> = tokio::select! {
        ended = receiving => ended,
        ended = playing => ended,
        _ = stop.changed() => Ok(()),
    };
    player.close().await;
    if ended.is_ok() {
        let _ = timeout(END_TIMEOUT, data.finish()).await;
    }
    ended
}
