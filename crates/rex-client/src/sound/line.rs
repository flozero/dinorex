//! A microphone or a speaker of the server, and the sound that flows.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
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
/// A microphone must not stay open for long when the server is silent: 20 seconds with this.
const PING_EVERY: Duration = Duration::from_secs(5);
/// How many parts wait, of 20 ms at most. When there is no more room, sound is lost: late sound
/// is worse.
const QUEUE: usize = 10;

/// The microphones and the speakers of the server that this client has now.
#[derive(Default)]
pub(crate) struct Sounds(Mutex<HashMap<BlockId, Weak<Source>>>);

/// A microphone or a speaker of the server. Who takes it again gets the same one.
struct Source {
    kind: Kind,
    helper: Arc<Helper>,
    state: Arc<watch::Sender<SoundState>>,
    /// Stops the sound that flows, or that is about to, when it changes. It counts from 1.
    stop: watch::Sender<u64>,
}

pub(super) struct Line {
    source: Arc<Source>,
    /// The number of `stop` when the sound was opened here. 0 when it never was.
    opened: AtomicU64,
}

impl Line {
    pub async fn take(shared: Arc<Shared>, session: SessionId, kind: Kind) -> Result<Line> {
        if shared.same_computer {
            // The speaker would hear itself.
            let why = "the programs of this computer already use its sound";
            return Err(Error::Unable(why.into()));
        }
        // One after the other, so that two do not make two blocks.
        let _taking = shared.taking.lock().await;
        let helper = match find(&shared, &session, kind).await? {
            Some(block) => Helper::borrow(&shared, &session, block).await?,
            None => Helper::new(&shared, &session, kind.flavor(), json!({})).await?,
        };
        let block = helper.block.clone();
        let known = lock(&shared.sounds.0).get(&block).and_then(Weak::upgrade);
        let source = match known {
            Some(source) => source,
            None => Source::start(kind, helper).await?,
        };
        let mut sounds = lock(&shared.sounds.0);
        sounds.retain(|_, source| source.strong_count() > 0);
        sounds.insert(block, Arc::downgrade(&source));
        Ok(Line {
            source,
            opened: AtomicU64::new(0),
        })
    }

    pub fn state(&self) -> SoundState {
        self.source.state.borrow().clone()
    }

    pub fn follow(&self) -> SoundFollower {
        SoundFollower(self.source.state.subscribe())
    }

    pub fn close(&self) {
        self.source.stop.send_modify(|stop| *stop += 1);
    }

    pub fn open(&self, device: Device) -> Reply<()> {
        let source = &self.source;
        let mut stop = source.stop.subscribe();
        self.opened.store(*stop.borrow(), Ordering::Relaxed);
        // Not the source itself: it must go away with its last line, which stops the sound.
        let (kind, helper, state) = (source.kind, source.helper.clone(), source.state.clone());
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
            let ended = flow(kind, &helper, &state, &device, &mut stop, &mut told).await;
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

impl Drop for Line {
    fn drop(&mut self) {
        let opened = *self.opened.get_mut();
        // Unless it was closed since then: the sound of another line goes on.
        self.source.stop.send_if_modified(|stop| {
            let is_ours = *stop == opened;
            *stop += u64::from(is_ours);
            is_ours
        });
    }
}

impl Source {
    async fn start(kind: Kind, helper: Helper) -> Result<Arc<Source>> {
        let shared = helper.shared.clone();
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
        Ok(Arc::new(Source {
            kind,
            helper: Arc::new(helper),
            state,
            stop: watch::Sender::new(1),
        }))
    }
}

/// Connects, then lets the sound flow until `stop`.
async fn flow(
    kind: Kind,
    helper: &Helper,
    state: &watch::Sender<SoundState>,
    device: &Device,
    stop: &mut Stop,
    opened: &mut impl FnMut(),
) -> Result<()> {
    let connecting = async {
        wait_ready(state).await?;
        let shown = Shown::new(&helper.shared, kind, &helper.session)?;
        Ok::<_, Error>((shown, connect(helper, kind).await?))
    };
    // What shows the device goes away after it: the state never hides an open microphone.
    let (_shown, data) = tokio::select! {
        connected = connecting => connected?,
        _ = stop.changed() => return Ok(()),
    };
    match kind {
        Kind::Microphone => {
            let recorder = unless_stopped(stop, || Recorder::open(device))?;
            record(recorder, data, stop, opened).await
        }
        Kind::Speaker => {
            let player = unless_stopped(stop, || Player::open(device))?;
            play(player, data, stop, opened).await
        }
    }
}

type Stop = watch::Receiver<u64>;

/// Opens a device, unless the sound was closed meanwhile. `Line::close` waits for the end of
/// this, so nothing opens after it.
fn unless_stopped<T>(stop: &Stop, open: impl FnOnce() -> Result<T>) -> Result<T> {
    let now = stop.borrow();
    if now.has_changed() || stop.has_changed().is_err() {
        return Err(Error::Cancelled);
    }
    open()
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
    let mut data = Data::open(&helper.shared, session, block, SOUND, kind.protocol()).await?;
    data.set_ping_every(PING_EVERY);
    Ok(data)
}

/// Sends what this computer hears, until `stop`.
async fn record(
    mut recorder: Recorder,
    mut data: Data,
    stop: &mut Stop,
    opened: &mut impl FnMut(),
) -> Result<()> {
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
    mut player: Player,
    mut data: Data,
    stop: &mut Stop,
    opened: &mut impl FnMut(),
) -> Result<()> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_opens_after_a_close() {
        let line = watch::Sender::new(1);
        let mut stop = line.subscribe();
        assert_eq!(unless_stopped(&stop, || Ok(1)), Ok(1));
        line.send_modify(|stop| *stop += 1);
        let opened = unless_stopped(&stop, || -> Result<()> { panic!("it opened") });
        assert_eq!(opened, Err(Error::Cancelled));
        stop.mark_unchanged();
        drop(line);
        let opened = unless_stopped(&stop, || -> Result<()> { panic!("it opened") });
        assert_eq!(opened, Err(Error::Cancelled));
    }
}
