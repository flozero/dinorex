//! The microphone and the speaker of this computer, for the programs of a session elsewhere.
//!
//! - `card.rs`: the question before the microphone. Only the user can answer it.
//! - `sign.rs`: what is over the panes while one of them is open.

mod card;
mod sign;

pub use card::MicrophoneCard;
pub use sign::signs;
#[cfg(test)]
pub use sign::texts;

use crate::actions::Args;
use crate::failure;
use crate::hosts;
use crate::workspace::{Popup, Workspace};
use futures::future::{Either, select};
use gpui::{App, AppContext, Context, Entity, Global, Task, Window};
use rex_client::{Device, Error, Rex, SessionId, SoundFollower, SoundState, UserAgreed};
use std::time::Duration;

/// The server makes its devices when it is asked for them.
const PATIENCE: Duration = Duration::from_secs(10);

enum Kind {
    Microphone(UserAgreed),
    Speaker,
}

/// What is open, or on its way. Each task has the handle: without the task, nothing is open.
#[derive(Default)]
pub struct Sounds {
    microphone: Option<Task<()>>,
    speaker: Option<Task<()>>,
    /// Another one than the ones of the user, for the tests.
    pub device: Device,
}

struct Shared(Entity<Sounds>);

impl Global for Shared {}

pub fn init(cx: &mut App) {
    let sounds = cx.new(|_| Sounds::default());
    cx.set_global(Shared(sounds));
}

pub fn shared(cx: &App) -> &Entity<Sounds> {
    &cx.global::<Shared>().0
}

impl Sounds {
    fn open(&mut self, kind: Kind, rex: Rex, session: SessionId, cx: &mut Context<Self>) {
        let device = self.device.clone();
        let is_microphone = matches!(kind, Kind::Microphone(_));
        let task = cx.spawn(async move |sounds, cx| {
            let timer = cx.background_executor().timer(PATIENCE);
            let ended = keep_open(&rex, kind, &session, device, timer).await;
            let _ = sounds.update(cx, |sounds, cx| {
                sounds.forget(is_microphone, cx);
                if let Err(error) = ended {
                    let title = match is_microphone {
                        true => "Microphone Closed",
                        false => "Speaker Closed",
                    };
                    failure::tell_copy(title, &error, cx);
                }
            });
        });
        match is_microphone {
            true => self.microphone = Some(task),
            false => self.speaker = Some(task),
        }
        cx.notify();
    }

    /// Closes the microphone, or the speaker, at once.
    fn forget(&mut self, is_microphone: bool, cx: &mut Context<Self>) {
        match is_microphone {
            true => self.microphone = None,
            false => self.speaker = None,
        }
        cx.notify();
    }
}

/// Opens it, and waits for its end.
async fn keep_open(
    rex: &Rex,
    kind: Kind,
    session: &SessionId,
    device: Device,
    patience: Task<()>,
) -> Result<(), Error> {
    match kind {
        Kind::Microphone(agreed) => {
            let microphone = rex.microphone(session).await?;
            ready(microphone.state(), microphone.follow(), patience).await?;
            microphone.open(agreed, device).await?;
            end(microphone.state(), microphone.follow()).await
        }
        Kind::Speaker => {
            let speaker = rex.speaker(session).await?;
            ready(speaker.state(), speaker.follow(), patience).await?;
            speaker.open(device).await?;
            end(speaker.state(), speaker.follow()).await
        }
    }
}

/// The server first says that it sets the device up, as a problem: only one that lasts counts.
async fn ready(
    mut state: SoundState,
    mut follower: SoundFollower,
    mut patience: Task<()>,
) -> Result<(), Error> {
    while !state.ready {
        let changed = std::pin::pin!(follower.changed());
        match select(changed, &mut patience).await {
            Either::Left((Some(next), _)) => state = next,
            Either::Left((None, _)) => return Err(Error::Cancelled),
            Either::Right(_) => {
                let problem = state.problem;
                let problem = problem.unwrap_or("The server has no sound.".to_owned());
                return Err(Error::Unable(problem));
            }
        }
    }
    Ok(())
}

async fn end(mut state: SoundState, mut follower: SoundFollower) -> Result<(), Error> {
    while state.open {
        match follower.changed().await {
            Some(next) => state = next,
            None => return Ok(()),
        }
    }
    match state.last_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

fn same_computer(w: &Workspace, cx: &App) -> Option<&'static str> {
    let is_here = w.core().read(cx).is_same_computer();
    is_here.then_some("The programs of this computer use its sound already.")
}

pub fn no_microphone(_: &Args, w: &Workspace, cx: &App) -> Option<&'static str> {
    let is_open = shared(cx).read(cx).microphone.is_some();
    same_computer(w, cx).or(is_open.then_some("The microphone is open already."))
}

pub fn no_speaker(_: &Args, w: &Workspace, cx: &App) -> Option<&'static str> {
    let is_open = shared(cx).read(cx).speaker.is_some();
    same_computer(w, cx).or(is_open.then_some("The speaker is open already."))
}

pub fn microphone_closed(_: &Args, _: &Workspace, cx: &App) -> Option<&'static str> {
    let is_open = shared(cx).read(cx).microphone.is_some();
    (!is_open).then_some("The microphone is not open.")
}

pub fn speaker_closed(_: &Args, _: &Workspace, cx: &App) -> Option<&'static str> {
    let is_open = shared(cx).read(cx).speaker.is_some();
    (!is_open).then_some("The speaker is not open.")
}

/// Only asks. The answer comes from the card.
pub fn ask_microphone(w: &mut Workspace, _: &Args, _: &mut Window, cx: &mut Context<Workspace>) {
    let Some(session) = w.session(cx) else { return };
    let workspace = cx.entity();
    let name = session.label.clone();
    let host = hosts::name_of(w.host(cx), cx);
    let card = cx.new(|cx| MicrophoneCard::new(workspace, session.id.clone(), name, host, cx));
    w.open_popup(Popup::Microphone(card), cx);
}

pub fn open_speaker(w: &mut Workspace, _: &Args, _: &mut Window, cx: &mut Context<Workspace>) {
    if let Some(session) = w.current_session() {
        w.open_sound(Kind::Speaker, session, cx);
    }
}

pub fn close_microphone(_: &mut Workspace, _: &Args, _: &mut Window, cx: &mut Context<Workspace>) {
    close(true, cx);
}

pub fn close_speaker(_: &mut Workspace, _: &Args, _: &mut Window, cx: &mut Context<Workspace>) {
    close(false, cx);
}

fn close(is_microphone: bool, cx: &mut App) {
    let sounds = shared(cx).clone();
    sounds.update(cx, |sounds, cx| sounds.forget(is_microphone, cx));
}

impl Workspace {
    fn open_sound(&mut self, kind: Kind, session: SessionId, cx: &mut Context<Self>) {
        let rex = self.core().read(cx).rex().clone();
        let sounds = shared(cx).clone();
        sounds.update(cx, |sounds, cx| sounds.open(kind, rex, session, cx));
    }
}
