//! Every type of block, opened and used from the app, with a plugin of our own.

use super::keys::Keyboard;
use super::*;
use crate::actions::Call;
use crate::core::kinds::{BROWSER, VIEWER};
use crate::keymap;
use serde_json::{Value, json};

pub const INIT: &str = r#"rex.plugin{ name = "notes", module = "notes" }"#;
pub const NOTES: &str = "com.example.notes.list";
/// A block of a plugin that counts, and says the last key.
pub const PLUGIN: &str = r#"
local count = 0
local Notes = rex.block_type{
  name = "com.example.notes.list", title = "Notes",
  draw = function(self, f) f:print(1, 1, "notes " .. count) end,
}
Notes.keys["+"] = function(self) count = count + 1; self:redraw() end
Notes.methods.ten = {
  title = "Count to Ten", description = "Goes to ten.",
  run = function(self) count = 10; self:redraw() end,
}
"#;

impl Keyboard<'_> {
    /// Starts with a plugin, and some files in the home folder.
    pub fn with_plugin(cx: &mut TestAppContext) -> Keyboard<'_> {
        let mut test = Keyboard::start("", 1, cx);
        std::fs::write(test.folder().join("notes.lua"), PLUGIN).unwrap();
        for name in ["apple.txt", "banana.txt"] {
            let text = format!("this is {name}\n");
            std::fs::write(test.folder().join("home").join(name), text).unwrap();
        }
        test.write_init(INIT);
        test.app.wait("the plugin", |state| {
            state.catalog.block_type(NOTES).is_some()
        });
        test
    }

    pub fn perform(&mut self, call: Call) {
        let done = self.app.workspace(0, |workspace, window, cx| {
            actions::perform(workspace, &call, window, cx)
        });
        done.unwrap();
        self.app.rest();
    }

    pub fn open_type(&mut self, flavor: &str, place: &str, options: Value) {
        let call = Call::from("dinorex.block.open")
            .with("type", flavor)
            .with("where", place)
            .with("options", options);
        self.perform(call);
        self.app.rest();
    }

    /// The whole screen of the focused pane, as the server has it.
    pub fn screen(&mut self) -> String {
        let (session, pane) = self
            .app
            .workspace(0, |workspace, _, cx| workspace.current_pane(cx).unwrap());
        let screen = self.rex.call_block(&session, &pane, "format", json!({}));
        screen.wait().unwrap()["content"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    #[track_caller]
    pub fn shows(&mut self, text: &str) {
        let end = Instant::now() + PATIENCE;
        loop {
            let screen = self.screen();
            if screen.contains(text) {
                return;
            }
            assert!(Instant::now() < end, "no {text:?} in {screen}");
            self.app.rest();
        }
    }

    /// Alt and this key, that has this place on the keyboard: the server needs both.
    fn press_alt(&mut self, letter: char, code: u32) {
        self.hold_modifiers(gpui::Modifiers::alt());
        gpui::set_raw_key(Some(gpui::RawKey {
            code,
            pressed: true,
            unshifted: Some(letter),
            consumed: gpui::Modifiers::default(),
            num_lock: false,
        }));
        self.press(&format!("alt-{letter}"));
        gpui::set_raw_key(None);
        self.hold_modifiers(gpui::Modifiers::default());
    }

    fn hold_modifiers(&mut self, modifiers: gpui::Modifiers) {
        let changed = gpui::ModifiersChangedEvent {
            modifiers,
            ..Default::default()
        };
        let window = self.app.windows[0];
        let hold = move |_, window: &mut Window, cx: &mut gpui::App| {
            window.dispatch_event(gpui::PlatformInput::ModifiersChanged(changed), cx);
        };
        window.update(self.app.cx, hold).unwrap();
    }

    pub fn title(&mut self) -> String {
        self.app.workspace(0, |workspace, _, cx| {
            let block = workspace.current_block(cx).unwrap();
            workspace.core().read(cx).block_title(&block).plain()
        })
    }

    pub fn home(&self) -> String {
        self.folder().join("home").display().to_string()
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn blocks_of_every_type_open_and_take_the_keys(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_plugin(cx);
    test.open_type(NOTES, "right", json!({}));
    assert_eq!(test.panes().0.len(), 2);
    test.shows("notes 0");
    test.press("+ +");
    test.shows("notes 2");
    assert_eq!(test.title(), "Notes");

    let home = test.home();
    test.open_type(BROWSER, "tab", json!({ "working_dir": home }));
    assert_eq!(test.panes().0.len(), 1);
    test.shows("apple.txt");
    assert!(test.title().starts_with("Files "), "{}", test.title());

    let path = format!("{home}/banana.txt");
    test.open_type(VIEWER, "down", json!({ "path": path }));
    test.shows("this is banana.txt");
    let title = test.title();
    assert!(title.contains("banana.txt"), "{title}");

    // A shell that opens beside them has the keyboard.
    test.open_type(SHELL_FLAVOR, "auto", json!({}));
    test.shows("$");
    test.press("e c h o space h i enter");
    test.shows("\nhi");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_type_that_cannot_open_says_why(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_plugin(cx);
    let why_not = |test: &mut Keyboard, flavor: &'static str| {
        let call = Call::from("dinorex.block.open").with("type", flavor);
        test.app
            .workspace(0, |workspace, _, cx| actions::why_not(&call, workspace, cx))
    };
    assert_eq!(why_not(&mut test, NOTES), None);
    assert!(why_not(&mut test, "com.example.none").is_some());
    assert!(why_not(&mut test, "com.superlogical.fs.fs").is_some());

    test.open_type(NOTES, "right", json!({}));
    test.shows("notes");
    let broken = format!("{PLUGIN}\nerror('no')");
    std::fs::write(test.folder().join("notes.lua"), broken).unwrap();
    let restart = json!({ "name": "notes" });
    drop(
        test.rex
            .call("server.plugin_restart", restart.clone())
            .wait(),
    );
    test.app.wait("the failure", |state| {
        let kind = state.catalog.block_type(NOTES);
        kind.is_some_and(|kind| kind.unavailable.is_some())
    });
    let reason = |test: &mut Keyboard| {
        let block = test
            .app
            .workspace(0, |workspace, _, cx| workspace.current_block(cx).unwrap());
        block.availability.map(|why| why.reason)
    };
    assert_eq!(reason(&mut test).as_deref(), Some("plugin_failed"));
    assert!(why_not(&mut test, NOTES).is_some());

    // The same pane goes on once the plugin works again.
    std::fs::write(test.folder().join("notes.lua"), PLUGIN).unwrap();
    test.rex
        .call("server.plugin_restart", restart)
        .wait()
        .unwrap();
    test.app.rest_for(Duration::from_secs(1));
    assert_eq!(reason(&mut test), None);
    test.shows("notes 0");
    test.press("+");
    test.shows("notes 1");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_keys_of_a_block_come_before_the_ones_of_the_app(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_plugin(cx);
    let init = r#"
        rex.bind("n", "com.superlogical.fs.rename")
        rex.bind("alt+d", "com.superlogical.fs.toggle_hidden")
    "#;
    test.write_init(init);
    let home = test.home();
    std::fs::write(format!("{home}/.secret"), "").unwrap();
    test.open_type(BROWSER, "tab", json!({ "working_dir": home }));
    test.shows("apple.txt");
    assert!(!test.screen().contains(".secret"));
    // The app splits the pane with it elsewhere.
    test.press_alt('d', 32);
    test.shows(".secret");
    assert_eq!(test.panes().0.len(), 1);

    // In the field, the key is a letter.
    test.press("g n end n enter");
    test.app.rest();
    assert!(Path::new(&home).join(".secretn").exists());

    // The shortcuts that the user records in the app reach the block too.
    let set = |cx: &mut gpui::App| {
        let call = Call::from("com.superlogical.fs.toggle_hidden");
        let keys = keymap::Key::parse_all("m").unwrap();
        keymap::shared(cx).clone().update(cx, |shortcuts, cx| {
            shortcuts.set(&keys, &call, None, cx).unwrap();
        });
    };
    test.app.cx.update(set);
    test.app.rest();
    test.press("m");
    test.app.rest();
    assert!(!test.screen().contains(".secret"));

    // In a shell, the app has its key back.
    test.press("ctrl-shift-tab alt-d");
    assert_eq!(test.panes().0.len(), 2);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_actions_of_a_block_are_for_its_type(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_plugin(cx);
    let titles = |test: &mut Keyboard| {
        test.app.workspace(0, |workspace, _, cx| {
            let actions = crate::remote::block_actions(workspace, cx);
            let titles = actions.iter().map(|action| action.title.clone());
            titles.collect::<Vec<_>>()
        })
    };
    assert_eq!(titles(&mut test), ["Clear Terminal", "Reset Terminal"]);
    let home = test.home();
    std::fs::write(format!("{home}/.secret"), "").unwrap();
    test.open_type(BROWSER, "tab", json!({ "working_dir": home }));
    test.shows("apple.txt");
    assert!(titles(&mut test).contains(&"Rename".to_owned()));
    let shortcut = |test: &mut Keyboard, name: &'static str| {
        test.app.cx.update(|cx| actions::shortcut(name, cx))
    };
    let rename = "com.superlogical.fs.rename";
    assert_eq!(shortcut(&mut test, rename).as_deref(), Some("R"));

    test.press("ctrl-shift-p");
    test.write("toggle hidden files");
    test.press("enter");
    test.shows(".secret");

    // The block asks for the name itself.
    test.press("g");
    test.perform(Call::from(rename));
    test.press("end a enter");
    test.app.rest();
    assert!(Path::new(&home).join(".secreta").exists());
}

/// Another client can put them in a tab. The pane is there, says why it is empty, and closes.
#[gpui::test]
#[ignore = "needs the rex command"]
fn blocks_without_a_window_can_be_shown_and_closed(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let options = [
        ("com.superlogical.fs.fs", json!({})),
        (
            "com.superlogical.tunnel.dial",
            json!({ "host": "localhost", "port": 9 }),
        ),
        ("com.superlogical.tunnel.listen", json!({ "port": 0 })),
        ("com.superlogical.audio.microphone", json!({})),
        ("com.superlogical.audio.speaker", json!({})),
    ];
    for (flavor, options) in options {
        let mut spec = BlockSpec::new(flavor);
        spec.options = options.as_object().unwrap().clone();
        test.rex.new_window(&test.session, &spec, true).unwrap();
        test.app.rest_for(Duration::from_secs(1));
        let block = test
            .app
            .workspace(0, |workspace, _, cx| workspace.current_block(cx).unwrap());
        assert_eq!(block.flavor, flavor);
        test.press("alt-a x enter");
        test.press("ctrl-alt-w");
        test.app.animate(0);
    }
    test.press("o k");
    assert_eq!(test.text(), "ok");
}
