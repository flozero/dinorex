//! The microphone and the speaker of this computer, for the programs of a server.
//!
//! The server has a pretend microphone and a pretend speaker, "Rex Microphone" and "Rex Speaker".
//! [`Rex::microphone`] and [`Rex::speaker`] only connect to them. Sound flows between
//! `open` and `close`, and [`crate::State::sound`] says it. It does not start again by itself
//! after a lost connection.

mod device;
mod line;

use serde::Deserialize;
use tokio::sync::watch;

use crate::ids::*;
use crate::rex::{Reply, Rex};
use crate::view::or_default;
use crate::{Error, Result};
pub use device::Device;
use line::Line;
pub(crate) use line::Sounds;

/// The user was asked, and wants this computer to be heard on the server. Make one only then:
/// nothing else opens a microphone.
pub struct UserAgreed;

/// What is open on this computer now, for an indicator that is always visible.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SoundInUse {
    /// The session that hears this computer.
    pub microphone: Option<SessionId>,
    /// The session that is heard here.
    pub speaker: Option<SessionId>,
}

/// How a microphone or a speaker of the server is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SoundState {
    /// Programs of the server can use it.
    pub ready: bool,
    /// Why it is not ready, in words for people.
    pub problem: Option<String>,
    /// A program of the server records, or plays, now.
    pub in_use: bool,
    /// Sound flows to or from this computer.
    pub open: bool,
    /// Why the sound stopped, unless it was closed here.
    pub last_error: Option<Error>,
    /// The block of the server is closed: ask for another one.
    pub gone: bool,
}

/// The status as the server writes it.
#[derive(Debug, Default, Deserialize)]
struct Status {
    #[serde(default)]
    ready: bool,
    /// A program records from it.
    #[serde(default)]
    listening: bool,
    /// A program plays into it.
    #[serde(default)]
    playing: bool,
    #[serde(default, deserialize_with = "or_default")]
    problems: Vec<Problem>,
}

#[derive(Debug, Deserialize)]
struct Problem {
    #[serde(default)]
    message: String,
}

impl SoundState {
    fn read(&mut self, status: Status) {
        self.ready = status.ready;
        self.in_use = status.listening || status.playing;
        let problem = status.problems.into_iter().next();
        self.problem = problem.map(|problem| problem.message);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Microphone,
    Speaker,
}

impl Kind {
    fn flavor(self) -> &'static str {
        match self {
            Kind::Microphone => "com.superlogical.audio.microphone",
            Kind::Speaker => "com.superlogical.audio.speaker",
        }
    }

    /// The name of the protocol says the format: samples of 16 bits, little-endian.
    fn protocol(self) -> &'static str {
        match self {
            Kind::Microphone => "rex.data.audio.microphone.pcm16k.v1",
            Kind::Speaker => "rex.data.audio.speaker.pcm48k.stereo.v1",
        }
    }
}

/// The microphone of a server's session. Dropping it closes ours, and the last one gives it back.
/// Asking again for the same session gives the same microphone: each one can close it.
pub struct Microphone(Line);

/// The speaker of a server's session, shared like a [`Microphone`]. Dropping it stops the sound
/// that it opened.
pub struct Speaker(Line);

impl Rex {
    /// Takes the microphone of this session, from another device that may have it. This records
    /// nothing. The programs of the server then see a microphone, and
    /// [`SoundState::in_use`] says when one records: a good time to ask the user.
    pub fn microphone(&self, session: &SessionId) -> Reply<Microphone> {
        let line = Line::take(self.shared.clone(), session.clone(), Kind::Microphone);
        self.spawn(async move { Ok(Microphone(line.await?)) })
    }

    /// Takes the speaker of this session, from another device that may have it. Nothing plays
    /// before [`Speaker::open`].
    pub fn speaker(&self, session: &SessionId) -> Reply<Speaker> {
        let line = Line::take(self.shared.clone(), session.clone(), Kind::Speaker);
        self.spawn(async move { Ok(Speaker(line.await?)) })
    }
}

impl Microphone {
    /// Opens the microphone of this computer. The answer comes when it records, or
    /// [`Error::Cancelled`] when it was closed before: then it never opens.
    pub fn open(&self, _: UserAgreed, device: Device) -> Reply<()> {
        self.0.open(device)
    }

    pub fn close(&self) {
        self.0.close();
    }

    pub fn state(&self) -> SoundState {
        self.0.state()
    }

    pub fn follow(&self) -> SoundFollower {
        self.0.follow()
    }
}

impl Speaker {
    /// Plays here what the programs of the server play. On Linux, "Rex Speaker" is the default
    /// output of the server from now on, until `close`.
    pub fn open(&self, device: Device) -> Reply<()> {
        self.0.open(device)
    }

    pub fn close(&self) {
        self.0.close();
    }

    pub fn state(&self) -> SoundState {
        self.0.state()
    }

    pub fn follow(&self) -> SoundFollower {
        self.0.follow()
    }
}

/// Follows a microphone or a speaker, for example to draw it. It does not keep it open.
pub struct SoundFollower(watch::Receiver<SoundState>);

impl SoundFollower {
    /// Waits for the next change. `None` when the microphone or the speaker was dropped.
    pub async fn changed(&mut self) -> Option<SoundState> {
        self.0.changed().await.ok()?;
        Some(self.0.borrow_and_update().clone())
    }
}

fn already_open(kind: Kind) -> Result<()> {
    let name = match kind {
        Kind::Microphone => "microphone",
        Kind::Speaker => "speaker",
    };
    Err(Error::Unable(format!("the {name} is already open")))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_a_status() {
        let mut state = SoundState::default();
        let status = json!({"flavor": "speaker", "ready": false, "listening": false,
            "problems": [{"code": "new", "message": "Install it."}]});
        state.read(serde_json::from_value(status).unwrap());
        assert!(!state.ready && !state.in_use);
        assert_eq!(state.problem.as_deref(), Some("Install it."));
        let status = json!({"ready": true, "playing": true, "problems": null});
        state.read(serde_json::from_value(status).unwrap());
        assert!(state.ready && state.in_use && state.problem.is_none());
    }
}
