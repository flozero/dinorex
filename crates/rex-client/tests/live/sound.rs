//! These tests have a PipeWire of their own, without any device: nobody hears or records a thing.

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use rex_client::*;

use crate::client::Client;
use crate::folder::soon;
use crate::server::{Proxy, Server};

/// The output that nobody hears.
const OUTPUT: &str = "output";
/// A microphone that hears what is played in the output `HUM`.
const INPUT: &str = "test_microphone";
const HUM: &str = "hum";

/// A server with its sound, and this computer with another one.
struct Lab {
    there: PipeWire,
    here: PipeWire,
    /// The last one, because it deletes the folder of all.
    server: Server,
}

impl Lab {
    fn start() -> Self {
        let mut server = Server::prepare(&[]);
        let there = PipeWire::start(server.folder.clone());
        let here = PipeWire::start(server.folder.join("here"));
        here.load(&["module-null-sink", &format!("sink_name={OUTPUT}")]);
        here.load(&["module-null-sink", &format!("sink_name={HUM}")]);
        let (master, name) = (
            format!("master={HUM}.monitor"),
            format!("source_name={INPUT}"),
        );
        here.load(&["module-remap-source", &master, &name]);
        // The server looks for the sound when it starts.
        server.run();
        Lab {
            server,
            there,
            here,
        }
    }
}

struct PipeWire {
    folder: PathBuf,
}

impl Drop for PipeWire {
    fn drop(&mut self) {
        self.script("stop");
    }
}

impl PipeWire {
    fn start(folder: PathBuf) -> Self {
        let sound = PipeWire { folder };
        sound.script("start");
        sound
    }

    fn script(&self, action: &str) {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let script = root.join("../../docs/research/protocol/sound.sh");
        let mut command = Command::new("bash");
        command.arg(script).arg(action).env("LAB", &self.folder);
        assert!(command.stdout(Stdio::null()).status().unwrap().success());
    }

    fn command(&self, program: &str) -> Command {
        let mut command = Command::new(program);
        command
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap());
        command.env("XDG_RUNTIME_DIR", self.folder.join("run"));
        command
    }

    fn load(&self, module: &[&str]) {
        let mut command = self.command("pactl");
        command.arg("load-module").args(module);
        assert!(command.stdout(Stdio::null()).status().unwrap().success());
    }

    fn device(&self, name: &str) -> Device {
        Device {
            name: Some(name.into()),
            pipewire: Some(self.folder.join("run/pipewire-0")),
        }
    }

    /// Whether the client uses a device of this computer.
    fn is_open(&self) -> bool {
        let output = self.command("pw-dump").output().unwrap();
        String::from_utf8_lossy(&output.stdout).contains(r#""node.name": "dinorex""#)
    }

    /// A program that plays a tone in this device.
    fn play(&self, output: &str) -> Running {
        let tone = self.folder.join("tone");
        let samples =
            (0..48_000 * 30).map(|at: i32| if at / 50 % 2 == 0 { 9000_i16 } else { -9000 });
        std::fs::write(
            &tone,
            samples.flat_map(i16::to_le_bytes).collect::<Vec<_>>(),
        )
        .unwrap();
        let mut command = self.command("pw-cat");
        command.args(["--playback", "--raw", "--rate", "48000", "--channels", "1"]);
        command
            .args(["--format", "s16", "--target", output])
            .arg(tone);
        Running(command.spawn().unwrap())
    }

    /// Whether a program that records this device hears a tone.
    fn hears_tone(&self, input: &str) -> bool {
        let mut command = self.command("timeout");
        command.args(["1.5", "pw-cat", "--record", "--raw", "--rate", "48000"]);
        command.args(["--channels", "1", "--format", "s16", "--target", input]);
        if input == OUTPUT {
            command.args(["-P", "{ stream.capture.sink = true }"]);
        }
        let output = command.arg("-").output().unwrap();
        let (samples, _) = output.stdout.as_chunks();
        let samples = samples.iter().map(|two| i16::from_le_bytes(*two));
        // A quarter of a second.
        samples
            .filter(|sample| sample.unsigned_abs() > 3000)
            .count()
            > 12_000
    }
}

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn session(client: &Client) -> SessionId {
    client.session("sound", &BlockSpec::command(&["cat"])).0
}

#[test]
#[ignore = "needs the rex command"]
fn the_speaker_plays_here_what_plays_there() {
    let lab = Lab::start();
    let client = Client::far(&lab.server.socket());
    let session = session(&client);
    let speaker = client.rex.speaker(&session).wait().unwrap();
    assert!(!speaker.state().open && !lab.here.is_open());
    soon("the speaker", || speaker.state().ready);
    speaker.open(lab.here.device(OUTPUT)).wait().unwrap();
    assert!(speaker.state().open);
    assert_eq!(client.rex.state().sound.speaker.as_ref(), Some(&session));
    let again = speaker.open(lab.here.device(OUTPUT)).wait();
    assert!(again.is_err(), "it is already open");

    let program = lab.there.play("rex_speaker");
    assert!(lab.here.hears_tone(OUTPUT));
    soon("a program that plays", || speaker.state().in_use);
    speaker.close();
    soon("the end", || !lab.here.is_open());
    assert!(!lab.here.hears_tone(OUTPUT));
    soon("the state", || !speaker.state().open);
    assert_eq!(client.rex.state().sound, SoundInUse::default());
    assert_eq!(speaker.state().last_error, None);

    // It opens again, and goes away with its owner.
    speaker.open(lab.here.device(OUTPUT)).wait().unwrap();
    assert!(lab.here.hears_tone(OUTPUT));
    drop(speaker);
    soon("the end", || !lab.here.is_open());
    drop(program);
}

#[test]
#[ignore = "needs the rex command"]
fn the_microphone_is_heard_only_when_it_is_open() {
    let lab = Lab::start();
    let client = Client::far(&lab.server.socket());
    let session = session(&client);
    let microphone = client.rex.microphone(&session).wait().unwrap();
    soon("the microphone", || microphone.state().ready);
    let _voice = lab.here.play(HUM);
    assert!(lab.here.hears_tone(INPUT));
    assert!(!lab.here.is_open());
    assert!(!lab.there.hears_tone("rex_microphone"));

    let open = || microphone.open(UserAgreed, lab.here.device(INPUT)).wait();
    open().unwrap();
    assert!(lab.here.is_open());
    assert_eq!(client.rex.state().sound.microphone.as_ref(), Some(&session));
    assert!(lab.there.hears_tone("rex_microphone"));
    microphone.close();
    soon("the end", || client.rex.state().sound.microphone.is_none());
    assert!(!lab.here.is_open());
    assert!(!lab.there.hears_tone("rex_microphone"));

    let mut nowhere = lab.here.device(INPUT);
    nowhere.pipewire = Some(lab.server.folder.join("nothing"));
    let missing = microphone.open(UserAgreed, nowhere).wait();
    println!("{}", missing.unwrap_err());
    assert_eq!(client.rex.state().sound, SoundInUse::default());
    open().unwrap();
    client.rex.close();
    soon("the end with the client", || !lab.here.is_open());
}

#[test]
#[ignore = "needs the rex command"]
fn a_microphone_never_opens_after_a_close() {
    let lab = Lab::start();
    let proxy = Proxy::start(&lab.server);
    let client = Client::far(&proxy.socket);
    let session = session(&client);
    let microphone = client.rex.microphone(&session).wait().unwrap();
    soon("the microphone", || microphone.state().ready);
    proxy.slow_down(Duration::from_millis(200));
    let never_opens = || {
        for _ in 0..30 {
            assert!(!lab.here.is_open());
            sleep(Duration::from_millis(20));
        }
        assert_eq!(client.rex.state().sound, SoundInUse::default());
    };
    let opening = microphone.open(UserAgreed, lab.here.device(INPUT));
    sleep(Duration::from_millis(100));
    microphone.close();
    never_opens();
    assert_eq!(opening.wait(), Err(Error::Cancelled));

    let opening = microphone.open(UserAgreed, lab.here.device(INPUT));
    sleep(Duration::from_millis(100));
    drop(microphone);
    never_opens();
    assert_eq!(opening.wait(), Err(Error::Cancelled));
}

#[test]
#[ignore = "needs the rex command"]
fn a_microphone_can_be_taken_again() {
    let lab = Lab::start();
    let client = Client::far(&lab.server.socket());
    let session = session(&client);
    let take = || client.rex.microphone(&session).wait().unwrap();
    let open = |microphone: &Microphone| {
        let opened = microphone.open(UserAgreed, lab.here.device(INPUT));
        opened.wait().unwrap();
        assert!(lab.here.is_open());
    };
    let (first, second) = (take(), take());
    open(&second);
    // The one that goes away did not open it.
    drop(first);
    sleep(Duration::from_millis(500));
    assert!(second.state().ready && second.state().open && lab.here.is_open());
    // Each one can close it, and the one that opened it closes it when it goes.
    let third = take();
    third.close();
    soon("the end", || !second.state().open);
    assert!(!lab.here.is_open());
    open(&second);
    drop(second);
    soon("the end", || !third.state().open);
    assert!(!lab.here.is_open());

    // Given back and taken again at once.
    drop(third);
    for _ in 0..10 {
        drop(take());
    }
    let last = take();
    sleep(Duration::from_millis(500));
    assert!(!last.state().gone);
    open(&last);
    let request = serde_json::json!({ "session_id": session });
    let list = client
        .rex
        .call("session.list_blocks", request)
        .wait()
        .unwrap();
    assert_eq!(list["blocks"].as_array().unwrap().len(), 2);
}

#[test]
#[ignore = "needs the rex command"]
fn a_silent_connection_closes_the_microphone() {
    let lab = Lab::start();
    let proxy = Proxy::start(&lab.server);
    let client = Client::far(&proxy.socket);
    let session = session(&client);
    let microphone = client.rex.microphone(&session).wait().unwrap();
    let opened = microphone.open(UserAgreed, lab.here.device(INPUT));
    opened.wait().unwrap();
    // Nothing arrives any more, and nothing says so.
    proxy.mute();
    let start = Instant::now();
    while lab.here.is_open() {
        assert!(start.elapsed() < Duration::from_secs(30), "still open");
        sleep(Duration::from_millis(200));
    }
    println!("closed after {:?}", start.elapsed());
    assert_eq!(microphone.state().last_error, Some(Error::ConnectionLost));
    assert_eq!(client.rex.state().sound, SoundInUse::default());
}

#[test]
#[ignore = "needs the rex command"]
fn a_lost_connection_closes_the_microphone() {
    let lab = Lab::start();
    let proxy = Proxy::start(&lab.server);
    let client = Client::far(&proxy.socket);
    let session = session(&client);
    let microphone = client.rex.microphone(&session).wait().unwrap();
    let open = || microphone.open(UserAgreed, lab.here.device(INPUT)).wait();
    open().unwrap();
    proxy.cut();
    soon("the end", || !lab.here.is_open());
    assert_eq!(client.rex.state().sound, SoundInUse::default());
    assert!(microphone.state().last_error.is_some());
    client.wait("the server", State::is_connected);
    sleep(Duration::from_millis(300));
    assert!(!lab.here.is_open(), "nobody asked for it");
    open().unwrap();

    // Another device takes it.
    let other = Client::far(&lab.server.socket());
    let taken = other.rex.microphone(&session).wait().unwrap();
    soon("the end", || !microphone.state().open);
    assert!(!lab.here.is_open());
    println!("{}", microphone.state().last_error.unwrap());
    taken
        .open(UserAgreed, lab.here.device(INPUT))
        .wait()
        .unwrap();
}

#[test]
#[ignore = "needs the rex command"]
fn a_server_on_this_computer_has_its_sound_already() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    let session = session(&client);
    assert!(client.rex.speaker(&session).wait().is_err());
    assert!(client.rex.microphone(&session).wait().is_err());
    // A server without any sound says why.
    let far = Client::far(&server.socket());
    let speaker = far.rex.speaker(&session).wait().unwrap();
    println!("{:?}", speaker.state());
    let nowhere = Device {
        name: None,
        pipewire: Some(server.folder.join("nothing")),
    };
    let error = speaker.open(nowhere).wait().unwrap_err();
    println!("{error}");
    assert_eq!(far.rex.state().sound, SoundInUse::default());
}
