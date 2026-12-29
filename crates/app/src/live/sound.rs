//! The microphone and the speaker, with a PipeWire that has no real device: nobody hears a thing.

use super::keys::Keyboard;
use super::*;
use crate::actions::{Call, NotDone};
use crate::hosts::HostStatus;
use dinorex_ui::CALM;
use gpui::{KeyDownEvent, Keystroke, PlatformInput};
use std::process::{Command, Stdio};

/// The sound of one computer, in this folder.
struct PipeWire(PathBuf);

impl Drop for PipeWire {
    fn drop(&mut self) {
        self.script("stop");
    }
}

impl PipeWire {
    fn start(folder: PathBuf) -> Self {
        let sound = Self(folder);
        sound.script("start");
        sound
    }

    fn script(&self, action: &str) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let script = root.join("../../docs/research/protocol/sound.sh");
        let mut command = Command::new("bash");
        command.arg(script).arg(action).env("LAB", &self.0);
        assert!(command.stdout(Stdio::null()).status().unwrap().success());
    }

    fn output(&self, program: &str, arguments: &[&str]) -> String {
        let mut command = Command::new(program);
        command.env_clear().args(arguments);
        command.env("PATH", std::env::var_os("PATH").unwrap());
        command.env("XDG_RUNTIME_DIR", self.0.join("run"));
        let output = command.output().unwrap();
        assert!(output.status.success(), "{program}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    /// Adds a device, and waits for the source it makes.
    fn load(&self, module: &[&str], source: &str) {
        self.output("pactl", &[&["load-module"], module].concat());
        let end = Instant::now() + PATIENCE;
        let sources = || self.output("pactl", &["list", "short", "sources"]);
        while !sources().contains(source) {
            assert!(Instant::now() < end, "no {source}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Whether dinorex uses a device of this computer.
    fn is_used(&self) -> bool {
        let dump = self.output("pw-dump", &[]);
        dump.contains(r#""node.name": "dinorex""#)
    }
}

struct Lab<'a> {
    here: PipeWire,
    _there: PipeWire,
    /// The last one, because its server deletes the folder of all.
    test: Keyboard<'a>,
}

impl<'a> Lab<'a> {
    fn start(cx: &'a mut TestAppContext) -> Self {
        let mut server = Server::prepare(&[]);
        let there = PipeWire::start(server.folder.clone());
        let here = PipeWire::start(server.folder.join("here"));
        // An output, and a microphone that hears it.
        here.load(&["module-null-sink", "sink_name=quiet"], "quiet.monitor");
        let module = "module-remap-source";
        let name = "source_name=quiet_microphone";
        here.load(&[module, "master=quiet.monitor", name], "quiet_microphone");
        // The server looks for the sound when it starts.
        server.run();
        let pipewire = here.0.join("run/pipewire-0");
        let test = Keyboard::start_on(server, "", 1, false, cx);
        test.app.cx.update(|cx| {
            let sounds = crate::sound::shared(cx).clone();
            sounds.update(cx, |sounds, _| {
                sounds.device = Device {
                    // The speaker takes the only output instead.
                    name: Some("quiet_microphone".into()),
                    pipewire: Some(pipewire),
                }
            });
        });
        Self {
            here,
            _there: there,
            test,
        }
    }

    fn is_asked(&mut self) -> bool {
        self.test
            .app
            .workspace(0, |workspace, _, _| workspace.is_asking_microphone())
    }

    fn wait_for(&mut self, what: &str, done: impl Fn(&SoundInUse) -> bool) {
        self.test.app.wait(what, |state| done(&state.sound));
    }
}

const OPEN: &str = "dinorex.microphone.open";

#[gpui::test]
#[ignore = "needs the rex command"]
fn only_the_user_opens_the_microphone(cx: &mut TestAppContext) {
    let mut lab = Lab::start(cx);
    let script = |lab: &mut Lab, name: &'static str| {
        let call = Call::from(name);
        lab.test.app.workspace(0, |workspace, window, cx| {
            workspace.perform_about(None, Origin::Api, &call, window, cx)
        })
    };
    // A script can ask, and that is all.
    script(&mut lab, OPEN).unwrap();
    lab.test.app.animate(0);
    assert!(lab.is_asked());
    lab.test.app.rest_for(CALM);
    let again = script(&mut lab, OPEN);
    assert!(matches!(again, Err(NotDone::Unavailable(_))), "{again:?}");
    assert!(lab.is_asked());

    // Enter was down since before the question.
    let held = PlatformInput::KeyDown(KeyDownEvent {
        keystroke: Keystroke::parse("enter").unwrap(),
        is_held: true,
        prefer_character_input: false,
    });
    let window = lab.test.app.windows[0];
    let send = |_, window: &mut Window, cx: &mut gpui::App| {
        window.dispatch_event(held, cx);
    };
    window.update(lab.test.app.cx, send).unwrap();
    lab.test.app.rest();
    // The end of what was being typed.
    lab.test.press("l s enter");
    assert!(lab.is_asked());
    lab.test.press("escape");
    assert!(!lab.is_asked());
    lab.test.app.rest_for(Duration::from_millis(500));
    assert_eq!(lab.test.app.state().sound, SoundInUse::default());
    assert!(!lab.here.is_used());
    // Nothing of it was for the terminal, that has the keyboard again.
    lab.test.press("o k");
    assert_eq!(lab.test.text(), "ok");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_microphone_opens_after_a_yes_and_closes_at_once(cx: &mut TestAppContext) {
    let mut lab = Lab::start(cx);
    lab.test.perform(Call::from(OPEN));
    lab.test.app.animate(0);
    lab.test.app.rest_for(CALM + Duration::from_millis(100));
    lab.test.press("enter");
    assert!(!lab.is_asked());
    let session = lab.test.session.clone();
    lab.wait_for("the microphone", |sound| {
        sound.microphone.as_ref() == Some(&session)
    });
    assert!(lab.here.is_used());
    lab.test.press("o k");
    assert_eq!(lab.test.text(), "ok");

    lab.test.perform(Call::from("dinorex.microphone.close"));
    lab.wait_for("the end", |sound| sound.microphone.is_none());
    lab.test.app.rest();
    assert!(!lab.here.is_used());
    // It was closed here: there is nothing to say.
    assert_eq!(lab.test.app.notice(0), None);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_window_on_another_host_says_that_the_microphone_is_open(cx: &mut TestAppContext) {
    let far = Server::start();
    session(&TestApp::other(&far), 1);
    let mut lab = Lab::start(cx);
    let host = lab.test.app.add_host("Studio", &far.socket());
    let is_connected = HostStatus::is_connected;
    lab.test
        .app
        .wait_host(&host, "the connection", is_connected);
    lab.test.app.key(0, "escape");
    lab.test.perform(Call::from(OPEN));
    lab.test.app.animate(0);
    lab.test.app.rest_for(CALM + Duration::from_millis(100));
    lab.test.press("enter");
    lab.wait_for("the microphone", |sound| sound.microphone.is_some());
    lab.test.app.enter(&host);
    let texts = lab.test.app.cx.update(|cx| crate::sound::texts(cx));
    assert_eq!(texts.len(), 1);
    assert!(texts[0].ends_with("hears you"), "{texts:?}");
    assert!(lab.here.is_used());
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_speaker_opens_and_closes(cx: &mut TestAppContext) {
    let mut lab = Lab::start(cx);
    lab.test.perform(Call::from("dinorex.speaker.open"));
    lab.wait_for("the speaker", |sound| sound.speaker.is_some());
    assert!(lab.here.is_used());
    lab.test.perform(Call::from("dinorex.speaker.close"));
    lab.wait_for("the end", |sound| sound.speaker.is_none());
    lab.test.app.rest();
    assert!(!lab.here.is_used());
}
