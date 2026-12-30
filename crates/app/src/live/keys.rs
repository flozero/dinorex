//! Shortcuts from the keyboard to what they do, with an `init.lua` that a server reads.

use super::*;
use crate::actions::Call;
use crate::keymap::{self, Key};
use gpui::{App, ClipboardItem};
use serde_json::json;

/// After this long, the client gives up on an answer.
const CALL_TIMEOUT: Duration = Duration::from_secs(10);

/// An app with one session of this many tabs, whose panes run `cat`.
pub struct Keyboard<'a> {
    server: Server,
    pub rex: Rex,
    pub session: SessionId,
    pub tabs: Vec<WindowId>,
    pub app: TestApp<'a>,
}

impl<'a> Keyboard<'a> {
    pub fn start(init_lua: &str, tabs: usize, cx: &'a mut TestAppContext) -> Self {
        Self::start_with(init_lua, tabs, true, cx)
    }

    /// `same_computer`: whether the app is told that the server is on this computer.
    pub fn start_with(
        init_lua: &str,
        tabs: usize,
        same_computer: bool,
        cx: &'a mut TestAppContext,
    ) -> Self {
        Self::start_on(Server::start(), init_lua, tabs, same_computer, cx)
    }

    pub fn start_on(
        server: Server,
        init_lua: &str,
        tabs: usize,
        same_computer: bool,
        cx: &'a mut TestAppContext,
    ) -> Self {
        std::fs::write(server.folder.join("init.lua"), init_lua).unwrap();
        let rex = TestApp::other(&server);
        reload(&rex);
        let (session, tabs) = session(&rex, tabs);
        let file = server.folder.join("config/shortcuts.json");
        let windows = vec![showing(&session)];
        let options = Options {
            same_computer,
            ..options(&server.socket())
        };
        let mut app = TestApp::open_with(options, Some(file), windows, cx);
        app.rest();
        Self {
            server,
            rex,
            session,
            tabs,
            app,
        }
    }

    /// Only an active window counts as a visit.
    pub fn comes_to_the_front(&mut self) {
        self.app
            .workspace(0, |_, window, _| window.activate_window());
        self.app.rest();
    }

    pub fn folder(&self) -> &Path {
        &self.server.folder
    }

    /// The sessions come back, with new programs.
    pub fn restart_server(&mut self) {
        self.server.stop();
        self.server.run();
    }

    pub fn socket(&self) -> PathBuf {
        self.server.socket()
    }

    fn file(&self) -> PathBuf {
        self.server.folder.join("config/shortcuts.json")
    }

    pub fn write_init(&mut self, init_lua: &str) {
        std::fs::write(self.server.folder.join("init.lua"), init_lua).unwrap();
        reload(&self.rex);
        self.app.rest();
    }

    /// Types keys as `ctrl-b c`, and lets the server follow.
    pub fn press(&mut self, keys: &str) {
        self.app.key(0, keys);
        self.app.rest();
    }

    /// The panes of the tab on screen, and the focused one.
    pub fn panes(&mut self) -> (Vec<BlockId>, BlockId) {
        self.app.workspace(0, |workspace, _, cx| {
            let session = workspace.session(cx).unwrap();
            let tab = workspace.tab(&session).unwrap();
            let panes = tab.blocks().map(|block| block.id.clone()).collect();
            (panes, tab.focused_block.clone().unwrap())
        })
    }

    fn count(&mut self) -> usize {
        self.panes().0.len()
    }

    pub fn is_zoomed(&mut self) -> bool {
        self.app.workspace(0, |workspace, _, cx| {
            let session = workspace.session(cx).unwrap();
            workspace.tab(&session).unwrap().zoomed_block.is_some()
        })
    }

    /// What was typed on the last line of the focused pane, that runs `cat` or a shell.
    pub fn text(&mut self) -> String {
        let pane = |workspace: &mut Workspace, _: &mut _, cx: &mut Context<Workspace>| {
            workspace.current_pane(cx).unwrap()
        };
        let (session, pane) = self.app.workspace(0, pane);
        let screen = self.rex.call_block(&session, &pane, "format", json!({}));
        let screen = screen.wait().unwrap();
        let line = screen["content"].as_str().unwrap().trim_end();
        let line = line.lines().next_back().unwrap_or_default();
        match line.ends_with('$') {
            true => String::new(),
            false => line.split("$ ").last().unwrap_or_default().to_owned(),
        }
    }

    /// The line of the scrollback at the top of the focused pane.
    pub fn first_line(&mut self) -> f64 {
        self.app.animate(0);
        self.app.rest();
        self.app.workspace(0, |workspace, _, cx| {
            let terminal = workspace.terminal(cx).unwrap();
            terminal.read(cx).first_line()
        })
    }

    fn mode(&mut self) -> Option<String> {
        let mode = |workspace: &mut Workspace| workspace.keys().mode().map(str::to_owned);
        self.app.workspace(0, |workspace, _, _| mode(workspace))
    }

    fn change_shortcuts(
        &mut self,
        change: impl FnOnce(
            &mut keymap::Shortcuts,
            &mut Context<keymap::Shortcuts>,
        ) -> Result<(), String>,
    ) -> Result<(), String> {
        let done = self.app.cx.update(|cx| {
            let shortcuts = keymap::shared(cx).clone();
            shortcuts.update(cx, change)
        });
        self.app.rest();
        done
    }

    pub fn shortcut(&mut self, action: &'static str) -> Option<String> {
        let shown = self.app.cx.update(|cx| actions::shortcut(action, cx));
        shown.map(|keys| keys.to_string())
    }
}

pub fn reload(rex: &Rex) {
    let reload = rex.call("server.config_reload", json!({}));
    reload.wait().unwrap();
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_default_shortcuts_of_tabs_and_sessions(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 3, cx);
    let tabs = test.tabs.clone();
    let steps = [
        ("ctrl-tab", 1),
        ("ctrl-shift-]", 2),
        ("ctrl-shift-tab", 1),
        ("ctrl-shift-[", 0),
        ("ctrl-shift-2", 1),
        ("ctrl-shift-9", 2),
        ("ctrl-shift-1", 0),
        // There is no fifth tab.
        ("ctrl-shift-5", 0),
    ];
    for (keys, tab) in steps {
        test.press(keys);
        assert_eq!(test.app.tab(0).as_ref(), Some(&tabs[tab]), "{keys}");
    }
    let order = |test: &mut Keyboard| TestApp::server_tabs(&test.rex, &test.session).unwrap();
    test.press("ctrl-shift-pagedown");
    assert_eq!(order(&mut test)[1], tabs[0]);
    test.press("ctrl-shift-pageup");
    assert_eq!(order(&mut test), tabs);

    test.press("alt-t");
    assert_eq!(order(&mut test).len(), 4);
    test.app.animate(0);
    test.press("ctrl-alt-w");
    assert_eq!(order(&mut test), tabs);
    assert_eq!(test.app.notice(0).as_deref(), Some("Tab Closed"));
    test.press("ctrl-shift-.");
    assert_eq!(test.app.notice(0), None);
    test.press("ctrl-shift-t");
    assert_eq!(order(&mut test).len(), 4);

    test.press("alt-n");
    let shown = |workspace: &mut Workspace| workspace.session_id().cloned();
    let new = test.app.workspace(0, |workspace, _, _| shown(workspace));
    assert_ne!(new.as_ref(), Some(&test.session));
    test.press("alt-k");
    let is_open = |test: &mut Keyboard| {
        let open = |workspace: &mut Workspace| workspace.is_picking("sessions");
        test.app.workspace(0, |workspace, _, _| open(workspace))
    };
    assert!(is_open(&mut test));
    test.press("ctrl-1");
    let now = test.app.workspace(0, |workspace, _, _| shown(workspace));
    assert_eq!(now.as_ref(), Some(&test.session));
    test.press("alt-k");
    assert!(is_open(&mut test));
    // The other shortcuts wait for the end of the list.
    test.press("alt-t alt-k");
    assert!(!is_open(&mut test));
    assert_eq!(order(&mut test).len(), 4);

    // A bar becomes a sidebar.
    for keys in ["ctrl-shift-s", "ctrl-shift-s", "alt-/", "alt-/"] {
        let before = test.app.cx.update(|cx| Settings::get(cx).toolbar_placement);
        test.press(keys);
        let after = test.app.cx.update(|cx| Settings::get(cx).toolbar_placement);
        assert_ne!(before, after, "{keys}");
    }
    // With a bar, the filter is the one of the activity.
    test.press("ctrl-alt-f");
    let filters = |workspace: &mut Workspace| workspace.activity_popup().is_some();
    assert!(test.app.workspace(0, |workspace, _, _| filters(workspace)));
    test.press("escape alt-r");
    test.press("ctrl-shift-n");
    assert_eq!(test.app.window_count(), 2);
    test.press("ctrl-shift-w");
    assert_eq!(test.app.window_count(), 1);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_default_shortcuts_of_panes(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let first = test.panes().1;
    // Each one opens a pane on its side, and the way back goes to the first one.
    let splits = [
        ("alt-d", "ctrl-alt-left"),
        ("alt-shift-d", "ctrl-alt-up"),
        ("alt-shift-right", "ctrl-alt-left"),
        ("alt-shift-down", "ctrl-alt-up"),
        ("alt-shift-left", "ctrl-alt-right"),
        ("alt-shift-up", "ctrl-alt-down"),
        ("ctrl-shift-d", "ctrl-alt-["),
    ];
    for (keys, back) in splits {
        test.press(keys);
        assert_eq!(test.count(), 2, "{keys}");
        let new = test.panes().1;
        assert_ne!(new, first, "{keys}");
        test.press(back);
        assert_eq!(test.panes().1, first, "{back}");
        test.press("alt-]");
        assert_eq!(test.panes().1, new);
        test.press("alt-[");
        assert_eq!(test.panes().1, first);
        test.press("ctrl-alt-[ ctrl-alt-]");
        assert_eq!(test.panes().1, first);
        test.press("alt-] alt-w");
        if test.count() == 2 {
            // A shell that starts can count as a program that works.
            test.app.animate(0);
            test.press("alt-w");
        }
        assert_eq!(test.count(), 1, "alt-w after {keys}");
    }

    test.press("alt-d");
    let (panes, new) = test.panes();
    test.press("ctrl-alt-shift-left");
    assert_eq!(test.panes().0, [new.clone(), first.clone()], "{panes:?}");
    test.press("ctrl-alt-shift-right");
    assert_eq!(test.panes().0, [first.clone(), new.clone()]);
    test.press("ctrl-alt-shift-down");
    test.press("ctrl-alt-up");
    assert_eq!(test.panes().1, first);
    test.press("ctrl-alt-down ctrl-alt-shift-up");
    test.press("ctrl-alt-down");
    assert_eq!(test.panes().1, first);

    test.press("ctrl-shift-enter");
    assert!(test.is_zoomed());
    test.press("ctrl-shift-enter");
    assert!(!test.is_zoomed());
    // No shortcut has typed anything.
    assert_eq!(test.text(), "");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_default_shortcuts_of_a_terminal(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let lines: Vec<_> = (0..200).map(|line| format!("line {line}")).collect();
    let (session, pane) = (test.session.clone(), test.panes().1);
    let paste = Input::Paste(lines.join("\n") + "\n");
    test.rex.input(&session, &pane, &paste).unwrap();
    test.app.animate(0);
    test.app.rest();
    let bottom = test.first_line();
    let mut before = bottom;
    for (keys, up) in [
        ("shift-pageup", true),
        ("shift-pageup", true),
        ("shift-pagedown", false),
        ("ctrl-shift-home", true),
        ("ctrl-shift-end", false),
    ] {
        test.press(keys);
        let now = test.first_line();
        assert_eq!(now < before, up, "{keys}: {before} then {now}");
        before = now;
    }
    assert_eq!(before, bottom);

    test.press("ctrl-shift-a ctrl-shift-c");
    let copied = |test: &mut Keyboard| {
        let item = test.app.cx.read_from_clipboard();
        item.and_then(|item| item.text()).unwrap_or_default()
    };
    assert!(copied(&mut test).contains("line 150"));
    test.app
        .cx
        .update(|cx| cx.write_to_clipboard(ClipboardItem::new_string("pasted".into())));
    test.press("ctrl-shift-v");
    assert!(test.text().ends_with("pasted"));
    test.press("ctrl-shift-x");
    assert_eq!(copied(&mut test), "pasted");

    let size = |test: &mut Keyboard| {
        test.app.animate(0);
        test.app.workspace(0, |workspace, _, cx| {
            let terminal = workspace.terminal(cx).unwrap();
            terminal.read(cx).font_size(cx)
        })
    };
    let usual = size(&mut test);
    for (keys, change) in [
        ("ctrl-=", 1.),
        ("ctrl-+", 2.),
        ("ctrl--", 1.),
        ("ctrl-0", 0.),
        ("ctrl-alt-=", 1.),
        ("ctrl-alt--", 0.),
        ("ctrl-alt-+", 1.),
        ("ctrl-alt-0", 0.),
    ] {
        test.press(keys);
        assert_eq!(size(&mut test) - usual, gpui::px(change), "{keys}");
    }
}

const INIT: &str = r#"
rex.bind("cmd+e", "pane.zoom")
rex.bind("cmd+k>s", "pane.split", { direction = "down" })
rex.bind("ctrl+b>shift+5", "pane.split", { direction = "right" })
rex.bind("j>k", "pane.split.right")
rex.unbind("cmd+d")
rex.unbind("alt+t", "client.tab.new")
rex.mode("panes", { exclusive = true })
rex.bind("alt+m", "client.mode.enter", { name = "panes" })
rex.bind("panes/s", "pane.split.right")
rex.bind("panes/left", "pane.resize", { direction = "left", amount = 10 })
rex.bind("ctrl+g", function(ctx, event) return false end)
rex.bind("ctrl+x>ctrl+s", function(ctx, event)
  rex.client.perform{ action = "pane.split", args = { direction = "down" } }
  return true
end)
rex.action{ name = "two_panes", title = "Two Panes", run = function(ctx, args)
  rex.client.queue("pane.split", { direction = "right" })
  rex.client.queue("pane.zoom")
end }
rex.bind("alt+2", "two_panes")
rex.bind("ctrl+alt+z", "com.superlogical.terminal.clear")
rex.bind("ctrl+alt+x", "pane.send_key", { key = "x" })
"#;

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_shortcuts_of_init_lua(cx: &mut TestAppContext) {
    let mut test = Keyboard::start(INIT, 1, cx);
    // Removed by the key of the Mac, and by ours.
    test.press("alt-d alt-t");
    let tabs = TestApp::server_tabs(&test.rex, &test.session).unwrap();
    assert_eq!((test.count(), tabs.len()), (1, 1));

    test.press("alt-k");
    assert_eq!(test.count(), 1);
    test.press("s");
    assert_eq!(test.count(), 2);
    test.press("alt-e");
    assert!(test.is_zoomed());
    test.press("cmd-e");
    assert!(!test.is_zoomed());
    test.press("ctrl-b shift-5");
    assert_eq!(test.count(), 3);
    test.press("ctrl-b escape s");
    assert_eq!((test.count(), test.text()), (3, "s".into()));
    test.press("ctrl-x ctrl-s");
    assert_eq!(test.count(), 4);
    test.press("alt-2");
    assert_eq!((test.count(), test.is_zoomed()), (5, true));
    test.press("alt-e ctrl-alt-x ctrl-alt-x");
    assert_eq!(test.text(), "xx");
    test.press("enter");
    test.press("ctrl-alt-z");
    assert_eq!(test.text(), "");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn typed_text_stays_in_order_around_a_sequence(cx: &mut TestAppContext) {
    let mut test = Keyboard::start(INIT, 1, cx);
    test.app.key(0, "a j b j j c");
    test.app.rest();
    assert_eq!(test.text(), "ajbjjc");
    // The function does not want the key: the program gets it.
    test.press("enter");
    test.press("ctrl-g");
    test.press("b");
    assert_eq!(test.text(), "^Gb");
    test.press("enter");
    test.press("j k");
    assert_eq!(test.count(), 2);
    // Another pane gets the focus: the first one gets its text.
    test.press("ctrl-alt-left");
    assert_eq!(test.text(), "b");
    test.press("j");
    assert_eq!(test.text(), "b");
    test.press("ctrl-alt-right ctrl-alt-left");
    assert_eq!(test.text(), "j");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_mode_takes_the_keys_until_escape(cx: &mut TestAppContext) {
    let mut test = Keyboard::start(INIT, 1, cx);
    test.press("alt-m");
    assert_eq!(test.mode().as_deref(), Some("panes"));
    test.press("s x alt-n");
    assert_eq!((test.count(), test.text()), (2, String::new()));
    assert_eq!(test.app.state().sessions.len(), 1);
    let ratio = |test: &mut Keyboard| {
        let state = test.app.state();
        let session = state.session(&test.session).unwrap();
        let layout = session.windows[0].tiled().unwrap().layout.clone();
        format!("{layout:?}")
    };
    let before = ratio(&mut test);
    test.press("left");
    assert_ne!(before, ratio(&mut test));
    test.press("escape x");
    assert_eq!((test.mode(), test.text()), (None, "x".into()));

    // The mode goes away with its definition.
    test.press("alt-m");
    test.write_init("");
    assert_eq!(test.mode(), None);
    test.press("alt-d");
    assert_eq!(test.count(), 3);
}

/// The names that only dinorex knows, as "Copy as Lua" writes them.
#[gpui::test]
#[ignore = "needs the rex command"]
fn the_actions_of_dinorex_in_init_lua(cx: &mut TestAppContext) {
    let init = "rex.bind(\"alt+f9\", \"dinorex.tab.restore\")";
    let mut test = Keyboard::start(init, 1, cx);
    assert_eq!(test.app.notice(0), None);
    let shown = test.shortcut("dinorex.tab.restore");
    assert_eq!(shown.as_deref(), Some("Alt+F9"));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_mistake_in_init_lua_is_told_once(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    assert_eq!(test.app.notice(0), None);
    test.write_init("rex.action{ name = 'broken', title = 5, run = function() end }");
    let notice = test.app.notice(0);
    assert_eq!(notice.as_deref(), Some("Mistake in Shortcuts"));
    test.press("ctrl-shift-.");
    test.write_init("rex.action{ name = 'broken', title = 5, run = function() end } -- same");
    assert_eq!(test.app.notice(0), None);
    // The other shortcuts still work.
    test.press("alt-d");
    assert_eq!(test.count(), 2);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_file_of_the_app_is_above_init_lua(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("rex.bind('alt+e', 'pane.split.right')", 1, cx);
    let keys = |keys| Key::parse_all(keys).unwrap();
    let split = Call::from("pane.split").with("direction", "down");
    let set = test.change_shortcuts(|shortcuts, cx| {
        shortcuts.set(&keys("alt+e"), &Call::from("pane.zoom"), None, cx)?;
        shortcuts.set(&keys("ctrl+b>c"), &split, None, cx)
    });
    assert_eq!(set, Ok(()));
    test.press("alt-e");
    assert_eq!(test.count(), 1);
    test.press("ctrl-b c");
    assert_eq!(test.count(), 2);
    test.press("alt-e");
    assert!(test.is_zoomed());

    let new_tab = Call::from("client.tab.new");
    let default = |shortcuts: &keymap::Shortcuts| {
        let mut bindings = shortcuts.keymap().bindings.iter();
        let found = bindings.find(|binding| binding.call() == new_tab);
        found.cloned()
    };
    let removed = test.change_shortcuts(|shortcuts, cx| {
        let binding = default(shortcuts).unwrap();
        shortcuts.remove(&binding, cx)
    });
    assert_eq!(removed, Ok(()));
    assert_eq!(test.shortcut("client.tab.new"), None);
    let reset = test.change_shortcuts(|shortcuts, cx| {
        shortcuts.reset("client.tab.new", cx)?;
        shortcuts.reset("pane.zoom", cx)
    });
    assert_eq!(reset, Ok(()));
    assert_eq!(test.shortcut("client.tab.new").as_deref(), Some("Alt+T"));

    // By hand.
    let file = test.file();
    let text = r#"{"shortcuts": [{"keys": "alt+e", "action": "client.tab.new"}]}"#;
    std::fs::write(&file, text).unwrap();
    test.app.rest();
    test.press("alt-e");
    let tabs = TestApp::server_tabs(&test.rex, &test.session).unwrap();
    assert_eq!(tabs.len(), 2);

    // A mistake: nothing changes, and the file stays as it is.
    std::fs::write(&file, "{").unwrap();
    test.app.rest();
    let notice = test.app.notice(0);
    assert_eq!(notice.as_deref(), Some("Mistake in Shortcuts"));
    assert_eq!(test.shortcut("client.tab.new").as_deref(), Some("Alt+E"));
    let refused = test.change_shortcuts(|shortcuts, cx| shortcuts.reset("pane.zoom", cx));
    assert!(refused.is_err());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{");
    std::fs::write(&file, "").unwrap();
    test.app.rest();
    assert_eq!(test.app.notice(0), None);
    test.press("alt-w");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_shortcuts_of_init_lua_come_back_with_the_connection(cx: &mut TestAppContext) {
    let server = Server::start();
    let proxy = Proxy::start(&server);
    std::fs::write(server.folder.join("init.lua"), INIT).unwrap();
    let rex = TestApp::other(&server);
    reload(&rex);
    let (session, _) = session(&rex, 1);
    let mut app = TestApp::open(&proxy.socket, vec![showing(&session)], cx);
    app.rest();
    proxy.cut();
    app.wait("the cut", |state| !state.is_connected());
    app.wait("the connection", State::is_connected);
    std::fs::write(
        server.folder.join("init.lua"),
        "rex.bind('alt+j', 'pane.zoom')",
    )
    .unwrap();
    reload(&rex);
    app.rest();
    let shown = app.cx.update(|cx| {
        ["pane.zoom", "client.tab.new"].map(|action| actions::shortcut(action, cx).unwrap())
    });
    assert_eq!(shown.map(|keys| keys.to_string()), ["Alt+J", "Alt+T"]);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn shortcuts_without_an_answer_are_asked_again(cx: &mut TestAppContext) {
    let server = Server::start();
    let proxy = Proxy::start(&server);
    let rex = TestApp::other(&server);
    let (session, _) = session(&rex, 1);
    let mut app = TestApp::open(&proxy.socket, vec![showing(&session)], cx);
    app.rest();
    proxy.mute();
    let init = "rex.bind('alt+j', 'pane.zoom')";
    std::fs::write(server.folder.join("init.lua"), init).unwrap();
    reload(&rex);
    app.rest();
    // The question is lost, but not the connection.
    std::thread::sleep(CALL_TIMEOUT + Duration::from_secs(1));
    proxy.slow_down(Duration::ZERO);
    app.rest();
    let zoom = |app: &mut TestApp| {
        let shown = app.cx.update(|cx| actions::shortcut("pane.zoom", cx));
        shown.map(|keys| keys.to_string())
    };
    assert_ne!(zoom(&mut app).as_deref(), Some("Alt+J"));
    app.cx.executor().advance_clock(Duration::from_secs(1));
    app.rest();
    assert!(app.state().is_connected());
    assert_eq!(zoom(&mut app).as_deref(), Some("Alt+J"));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn copy_mode_has_its_keys(cx: &mut TestAppContext) {
    let init = r#"
        rex.bind("copy/x", "pane.copy_mode.exit")
        rex.unbind("copy/shift+4")
        rex.unbind("copy/l")
    "#;
    let mut test = Keyboard::start(init, 1, cx);
    test.press("o n e space t w o");
    let copying = |test: &mut Keyboard| {
        test.app
            .workspace(0, |workspace, _, cx| workspace.is_copying(cx))
    };
    let copied = |test: &mut Keyboard| {
        let item = test.app.cx.read_from_clipboard();
        item.and_then(|item| item.text()).unwrap_or_default()
    };
    // Its keys select, and win over the shortcuts of the window.
    test.press("ctrl-shift-m");
    assert!(copying(&mut test));
    test.press("0 v e y");
    assert_eq!(copied(&mut test), "one");
    assert!(!copying(&mut test));
    test.press("ctrl-shift-m 0 ctrl-shift-right enter");
    assert_eq!(copied(&mut test), "one two");
    // The character to go to is not a shortcut, and a count is for the next motion.
    test.press("ctrl-shift-m 0 v f x f o h 2 b 2 e y");
    assert_eq!(copied(&mut test), "one two");

    // What init.lua changed: a key more, one less, and another action.
    test.press("ctrl-shift-m x");
    assert!(!copying(&mut test));
    test.press("ctrl-shift-m 0 v l y");
    assert_eq!(copied(&mut test), "o");
    test.press("ctrl-shift-m 0 v $ y");
    assert_eq!(copied(&mut test), "o");
    test.press("ctrl-shift-m z alt-t");
    assert_eq!(
        TestApp::server_tabs(&test.rex, &test.session)
            .unwrap()
            .len(),
        2
    );
    test.press("ctrl-shift-tab");
    test.press("escape");
    assert!(!copying(&mut test));
    assert_eq!(test.text(), "one two");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_find_bar_leaves_the_keyboard_to_the_next_pane(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    test.press("alt-d");
    test.press("ctrl-alt-left");
    let finding = |test: &mut Keyboard| {
        test.app.workspace(0, |workspace, window, cx| {
            let terminal = workspace.terminal(cx).unwrap();
            let terminal = terminal.read(cx);
            (terminal.is_finding(), terminal.has_focus(window, cx))
        })
    };
    test.press("ctrl-shift-f");
    assert_eq!(finding(&mut test), (true, true));
    test.press("a b");
    // The text is in the field.
    assert_eq!(test.text(), "");
    test.app
        .cx
        .update(|cx| cx.write_to_clipboard(ClipboardItem::new_string("pasted".into())));
    test.press("ctrl-shift-v alt-g ctrl-shift-g");
    assert_eq!(test.text(), "");
    test.press("ctrl-shift-a ctrl-shift-x");
    let item = test.app.cx.read_from_clipboard();
    assert_eq!(item.and_then(|item| item.text()).unwrap(), "abpasted");

    test.press("ctrl-alt-right");
    assert_eq!(finding(&mut test), (false, true));
    test.press("c");
    assert_eq!(test.text(), "c");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_shortcuts_jump_between_prompts(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let mark = r#"for n in 1 2 3; do printf '\033]133;A\007prompt %s\r\n' $n; seq 60; done"#;
    let block = BlockSpec::command(&["sh", "-c", &format!("{mark}; exec cat")]);
    let session = test.session.clone();
    test.rex.new_window(&session, &block, true).unwrap();
    test.app.rest();
    test.app.animate(0);
    test.app.rest();
    let top = |test: &mut Keyboard, keys| {
        test.press(keys);
        test.app.animate(0);
        test.app.workspace(0, |workspace, _, cx| {
            let terminal = workspace.terminal(cx).unwrap();
            terminal.read(cx).first_line()
        })
    };
    assert_eq!(top(&mut test, "ctrl-shift-up"), 122.);
    assert_eq!(top(&mut test, "ctrl-shift-up"), 61.);
    assert_eq!(top(&mut test, "ctrl-shift-down"), 122.);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_letter_with_shift_does_not_run_the_shortcut_without(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("rex.bind('ctrl+e', 'pane.zoom')", 1, cx);
    test.press("alt-d");
    test.press("alt-shift-w alt-shift-t alt-shift-n alt-shift-k ctrl-shift-e");
    assert_eq!((test.count(), test.is_zoomed()), (2, false));
    let tabs = TestApp::server_tabs(&test.rex, &test.session).unwrap();
    let sessions = test.app.state().sessions.len();
    let is_open = |workspace: &mut Workspace| workspace.is_picking("sessions");
    let list = test.app.workspace(0, |workspace, _, _| is_open(workspace));
    assert_eq!((tabs.len(), sessions, list), (1, 1, false));

    // Nor in copy mode, where Y and Q have no use.
    test.press("ctrl-shift-m shift-y shift-q");
    let copying = |workspace: &mut Workspace, cx: &App| workspace.is_copying(cx);
    assert!(
        test.app
            .workspace(0, |workspace, _, cx| copying(workspace, cx))
    );
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_reset_takes_the_keys_back(cx: &mut TestAppContext) {
    let init = r#"rex.bind("ctrl+alt+y", "client.tab.new")"#;
    let mut test = Keyboard::start(init, 1, cx);
    let action = "client.tab.new";
    let in_the_way = |test: &mut Keyboard| {
        test.app.cx.update(|cx| {
            let others = keymap::get(cx).in_the_way(action);
            let text = crate::settings::what_ends(&others, cx);
            (others, text)
        })
    };
    assert!(in_the_way(&mut test).0.is_empty());
    let has = |test: &mut Keyboard, keys: &str| {
        let keys = Key::parse_all(keys).unwrap();
        test.app.cx.update(|cx| {
            let mut bindings = keymap::get(cx).keymap().bindings.iter();
            bindings.any(|it| it.keys == keys && it.action == action)
        })
    };
    assert!(has(&mut test, "alt+t") && has(&mut test, "ctrl+alt+y"));
    // As the recorder does when the user gives the keys to other actions: a default one, and one
    // of `init.lua`.
    for (keys, other) in [("alt+t", "pane.zoom"), ("ctrl+alt+y", "pane.close")] {
        let keys = Key::parse_all(keys).unwrap();
        let given = test.change_shortcuts(|shortcuts, cx| {
            let mut bindings = shortcuts.keymap().bindings.iter();
            let old = bindings.find(|it| it.keys == keys && it.action == action);
            let old = old.cloned().unwrap();
            shortcuts.remove(&old, cx)?;
            shortcuts.set(&keys, &Call::from(other), None, cx)
        });
        assert_eq!(given, Ok(()));
    }
    let (others, text) = in_the_way(&mut test);
    assert_eq!(others.len(), 2, "{text}");
    for part in ["Alt+T runs", "Ctrl+Alt+Y runs", "They will no longer."] {
        assert!(text.contains(part), "{text}");
    }

    let back = test.change_shortcuts(|shortcuts, cx| shortcuts.take_back(action, &others, cx));
    assert_eq!(back, Ok(()));
    assert!(in_the_way(&mut test).0.is_empty());
    assert!(has(&mut test, "alt+t") && has(&mut test, "ctrl+alt+y"));
    for (count, keys) in [(2, "alt-t"), (3, "ctrl-alt-y")] {
        test.press(keys);
        let tabs = TestApp::server_tabs(&test.rex, &test.session).unwrap();
        assert_eq!(tabs.len(), count, "{keys}");
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn back_and_forward_go_through_the_zoom_and_activity(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let left = dinorex_ui::ToolbarPlacement::Left;
    test.app
        .change_settings(|settings| settings.toolbar_placement = left);
    test.press("alt-d");
    test.perform(Call::from("pane.zoom"));
    test.app.rest();
    test.perform(Call::from("client.sidebar.activity.toggle"));
    test.app.rest();
    let mut now = |step: &'static str| {
        if !step.is_empty() {
            test.perform(Call::from(step));
            test.app.rest();
        }
        let shows_activity = |workspace: &mut Workspace, cx: &App| workspace.shows_activity(cx);
        let activity = (test.app).workspace(0, |workspace, _, cx| shows_activity(workspace, cx));
        (test.is_zoomed(), activity)
    };
    let (back, forward) = ("client.navigate.back", "client.navigate.forward");
    assert_eq!(now(""), (true, true));
    assert_eq!(now(back), (true, false));
    assert_eq!(now(back), (false, false));
    assert_eq!(now(forward), (true, false));
    assert_eq!(now(forward), (true, true));
}
