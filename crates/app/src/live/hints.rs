//! The hints of a sequence, of a mode and of the tabs, while the keys are really pressed.

use super::keys::Keyboard;
use super::*;
use crate::hints::Told;
use gpui::Modifiers;

impl Keyboard<'_> {
    fn hint(&mut self) -> Option<Told> {
        self.app
            .workspace(0, |workspace, _, cx| workspace.hint(cx)?.told())
    }

    fn wait(&mut self) {
        self.app.cx.executor().advance_clock(Duration::from_secs(1));
        self.app.rest();
    }

    fn hold(&mut self, modifiers: Modifiers) {
        let window = self.app.windows[0];
        let mut cx = gpui::VisualTestContext::from_window(window, self.app.cx);
        cx.simulate_modifiers_change(modifiers);
    }

    fn tab_keys(&mut self) -> Vec<Option<String>> {
        let tabs = self.tabs.clone();
        self.app.workspace(0, |workspace, _, cx| {
            let keys = workspace.tab_keys(cx);
            let key = |tab| keys.get(tab).map(|key| key.to_string());
            tabs.iter().map(key).collect()
        })
    }
}

const INIT: &str = r#"
    rex.bind("ctrl+b>c", "client.tab.new")
    rex.bind("ctrl+b>/", "client.key_hints.show")
    rex.bind("ctrl+b>ctrl+x>z", "pane.zoom")
    for key, side in pairs({ h = "left", j = "down", k = "up", l = "right" }) do
        rex.bind("ctrl+b>" .. key, "pane.focus", { direction = side })
        rex.bind("move/" .. key, "pane.focus", { direction = side })
    end
    rex.bind("ctrl+r", "client.mode.enter", { name = "move" })
    rex.bind("ctrl+e", "client.mode.enter", { name = "move", once = true })
    rex.bind("move/g>z", "pane.zoom")
    rex.bind("move/g>/", "client.key_hints.show")
"#;

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_sequence_says_what_comes_next(cx: &mut TestAppContext) {
    let mut test = Keyboard::start(INIT, 1, cx);
    test.press("ctrl-b");
    assert_eq!(test.hint(), None);
    test.wait();
    let (chip, is_full, rows) = test.hint().unwrap();
    assert_eq!((chip.as_str(), is_full), ("Ctrl+B", false));
    assert!(rows.contains(&("Focus Pane".into(), "hjkl".into())));
    assert!(rows.contains(&("New Tab".into(), "c".into())));
    // The next key can come at any time.
    test.press("ctrl-x");
    assert_eq!(test.hint().unwrap().0, "Ctrl+B Ctrl+X");
    test.press("escape");
    assert_eq!(test.hint(), None);
    test.types_in_the_terminal("escaped");

    // The panel opens at once, and the sequence goes on.
    test.app
        .change_settings(|settings| settings.sequence_hints = false);
    test.press("ctrl-b");
    test.wait();
    assert_eq!(test.hint(), None);
    test.press("/");
    assert!(test.hint().unwrap().1);
    test.press("c");
    assert_eq!(test.hint(), None);
    let tabs = TestApp::server_tabs(&test.rex, &test.session).unwrap();
    assert_eq!(tabs.len(), 2);
    test.types_in_the_terminal("ran");

    // What does not go on with the sequence ends it.
    test.app
        .change_settings(|settings| settings.sequence_hints = true);
    test.press("ctrl-b");
    test.wait();
    test.press("q");
    assert_eq!(test.hint(), None);
    test.types_in_the_terminal("ended");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_mode_shows_its_name_and_its_keys(cx: &mut TestAppContext) {
    let mut test = Keyboard::start(INIT, 1, cx);
    test.press("alt-d ctrl-r");
    let (chip, is_full, rows) = test.hint().unwrap();
    assert_eq!((chip.as_str(), is_full), ("move", false));
    assert_eq!(rows[0], ("Focus Pane".into(), "hjkl".into()));
    let before = test.panes().1;
    test.press("h");
    assert_ne!(test.panes().1, before);
    assert!(test.hint().is_some());
    test.press("escape");
    assert_eq!(test.hint(), None);
    test.types_in_the_terminal("left");

    // A mode for one shortcut goes on while the hints open.
    test.press("ctrl-e g /");
    assert!(test.hint().unwrap().1);
    test.press("z");
    assert!(test.is_zoomed());
    assert_eq!(test.hint(), None);
    test.types_in_the_terminal("once");

    test.app
        .change_settings(|settings| settings.mode_hint = false);
    test.press("ctrl-r");
    assert_eq!(test.hint(), None);
    test.press("escape");
    test.types_in_the_terminal("hidden");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_tabs_show_their_shortcuts(cx: &mut TestAppContext) {
    let init = "
        rex.bind('ctrl+shift+2', 'pane.zoom')
        rex.bind('ctrl+b>1', 'client.tab.goto', { index = 1 })
    ";
    let mut test = Keyboard::start(init, 3, cx);
    let held = Modifiers::control_shift();
    let shown = |keys: [Option<&str>; 3]| keys.map(|key| key.map(str::to_owned)).to_vec();
    test.hold(held);
    assert_eq!(test.tab_keys(), shown([None; 3]));
    test.wait();
    // The second one does something else now.
    assert_eq!(test.tab_keys(), shown([Some("1"), None, Some("3")]));
    test.hold(Modifiers::default());
    assert_eq!(test.tab_keys(), shown([None; 3]));

    // Another key means another shortcut.
    test.hold(held);
    test.wait();
    test.press("ctrl-shift-3");
    assert_eq!(test.tab_keys(), shown([None; 3]));
    test.hold(Modifiers::control());
    test.wait();
    assert_eq!(test.tab_keys(), shown([None; 3]));
    test.hold(Modifiers::default());
    test.app
        .change_settings(|settings| settings.tab_shortcut_hints = false);
    test.hold(held);
    test.wait();
    assert_eq!(test.tab_keys(), shown([None; 3]));
    test.hold(Modifiers::default());
    test.types_in_the_terminal("released");
}
