//! The settings over the window: where the keys go, and what changes in the terminals.

use super::keys::Keyboard;
use super::*;
use crate::actions::Call;
use crate::settings::Screen;
use dinorex_ui::settings::ShownWhen;
use dinorex_ui::settings::list::{self, Page, Setting};
use dinorex_ui::{ColorScheme, Density, SidebarSwipe, Theme, ToolbarPlacement};

impl Keyboard<'_> {
    fn screen_of_settings<T>(&mut self, read: impl FnOnce(&Screen, &gpui::App) -> T) -> Option<T> {
        self.app.workspace(0, |workspace, _, cx| {
            let screen = workspace.settings()?;
            Some(read(screen.read(cx), cx))
        })
    }

    #[track_caller]
    fn is_on_settings(&mut self, page: Page) {
        assert_eq!(
            self.screen_of_settings(|screen, _| screen.page()),
            Some(page)
        );
    }

    fn settings(&mut self) -> Settings {
        self.app.cx.update(|cx| Settings::get(cx).clone())
    }

    /// Draws, as a window on screen does before the next key.
    fn draw(&mut self) {
        self.app.animate(0);
        self.app.rest();
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_keys_go_to_the_settings_and_back(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 2, cx);
    test.press("ctrl-,");
    test.draw();
    test.is_on_settings(Page::General);
    test.write("cursor");
    let searched = test.screen_of_settings(|screen, cx| screen.searched(cx));
    assert_eq!(searched.as_deref(), Some("cursor"));
    test.press("escape");
    assert_eq!(
        test.screen_of_settings(|screen, cx| screen.is_searching(cx)),
        Some(false)
    );
    test.press("down");
    test.is_on_settings(Page::RemoteHosts);
    test.press("up up");
    test.is_on_settings(Page::Server);

    // The shortcuts of the panes wait.
    test.press("alt-t");
    assert_eq!(test.panes().0.len(), 1);
    assert_eq!(
        TestApp::server_tabs(&test.rex, &test.session)
            .unwrap()
            .len(),
        2
    );
    // This one closes the settings, not the pane.
    test.press("alt-w");
    assert_eq!(test.screen_of_settings(|_, _| ()), None);
    assert_eq!(
        TestApp::server_tabs(&test.rex, &test.session)
            .unwrap()
            .len(),
        2
    );
    test.types_in_the_terminal("one");

    // The page is remembered.
    test.press("ctrl-,");
    test.draw();
    test.is_on_settings(Page::Server);
    test.press("escape");
    assert_eq!(test.screen_of_settings(|_, _| ()), None);
    test.types_in_the_terminal("two");

    test.perform(Call::from("client.settings").with("page", "terminal.cursor.style"));
    test.draw();
    test.is_on_settings(Page::Terminal);
    test.press("ctrl-,");
    test.types_in_the_terminal("three");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_palette_over_the_settings(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    test.press("ctrl-,");
    test.draw();
    // What is about the settings leaves them open.
    test.press("ctrl-shift-p");
    test.write("tint with theme");
    test.press("enter");
    assert!(test.settings().tint_with_theme);
    test.is_on_settings(Page::General);
    // What is about the panes closes them.
    test.press("ctrl-shift-p");
    test.write("split right");
    test.press("enter");
    assert_eq!(test.screen_of_settings(|_, _| ()), None);
    assert_eq!(test.panes().0.len(), 2);
    test.types_in_the_terminal("here");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_setting_in_the_palette_is_tried_then_taken_or_not(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let open = |test: &mut Keyboard| {
        test.press("ctrl-shift-p");
        test.write("change theme");
        test.press("enter");
        test.draw();
    };
    let shown = |test: &mut Keyboard| test.app.cx.update(|cx| Theme::get(cx).terminal.background);
    let (before, saved) = (shown(&mut test), test.settings());
    open(&mut test);
    test.press("down");
    assert_ne!(shown(&mut test), before, "a preview");
    test.press("escape escape");
    assert_eq!(shown(&mut test), before);
    assert!(test.settings() == saved);

    open(&mut test);
    test.press("down enter");
    assert_ne!(shown(&mut test), before);
    assert!(test.settings() != saved);
    test.types_in_the_terminal("ok");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn every_setting_is_an_action(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let call = |name: &str| Call {
        name: format!("client.setting.{name}").into(),
        args: Default::default(),
    };
    assert_eq!(test.settings().density, Density::Comfortable);
    test.perform(call("interface.panes.density"));
    assert_eq!(test.settings().density, Density::Compact);
    test.perform(call("terminal.typography.size").with("increase", 2));
    assert_eq!(test.settings().terminal_font_size, gpui::px(15.));
    test.perform(call("terminal.typography.size").with("reset", true));
    assert_eq!(test.settings().terminal_font_size, gpui::px(13.));
    test.perform(Call::from("client.appearance.switch_mode").with("mode", "light"));
    assert_eq!(test.settings().color_scheme, ColorScheme::Light);
    let wrong = call("interface.panes.density").with("value", "large");
    let done = test.app.workspace(0, |workspace, window, cx| {
        actions::perform(workspace, &wrong, window, cx).is_err()
    });
    assert!(done);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_shortcut_added_in_the_settings(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    test.perform(Call::from("client.settings").with("page", "shortcuts"));
    test.draw();
    test.press("ctrl-f");
    test.write("copy version");
    test.press("enter");
    test.draw();
    // The sheet has no shortcut yet: its first button adds one.
    test.press("tab enter");
    test.draw();
    test.press("ctrl-alt-y");
    test.draw();
    test.press("enter");
    test.draw();
    let keys = test.shortcut("client.version.copy");
    assert_eq!(keys.as_deref(), Some("Ctrl+Alt+Y"));
    test.press("escape");
    test.press("escape");
    test.press("escape");
    test.types_in_the_terminal("ok");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_folder_and_the_command_of_new_terminals(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let folder = test.folder().canonicalize().unwrap();
    let text = folder.to_string_lossy().into_owned();
    test.app.change_settings(|settings| {
        settings.new_session_folder = text.clone().into();
        settings.shell_command = "echo in $PWD; exec cat".into();
    });
    let count = test.app.state().sessions.len();
    test.press("alt-n");
    test.app
        .wait("the session", |state| state.sessions.len() == count + 1);
    test.app.rest();
    // The line can be longer than the pane.
    let shown = test.screen().replace('\n', "");
    assert!(shown.contains(&format!("in {text}")), "{shown}");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_command_that_is_not_there_gives_a_shell(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    test.app
        .change_settings(|settings| settings.shell_command = "no-such-shell -l".into());
    test.press("alt-t");
    let shown = test.screen().replace('\n', "");
    assert!(shown.contains("Could not find no-such-shell"), "{shown}");
    test.types_in_the_terminal("echo ok");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_hidden_toolbar_gives_its_room_to_the_panes(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let area = |test: &mut Keyboard| {
        test.draw();
        test.app
            .workspace(0, |workspace, _, _| workspace.pane_area.height)
    };
    let is_on = |test: &mut Keyboard| {
        test.app
            .workspace(0, |workspace, _, _| workspace.toolbar.is_on())
    };
    let docked = area(&mut test);
    test.press("ctrl-alt-t");
    assert!(!is_on(&mut test), "it is always there");
    test.app
        .change_settings(|settings| settings.toolbar_shown = ShownWhen::Hidden);
    let hidden = area(&mut test);
    assert!(hidden > docked);
    test.press("ctrl-alt-t");
    assert!(is_on(&mut test));
    assert_eq!(area(&mut test), hidden, "the bar is over the panes");
    test.app.cx.executor().advance_clock(Duration::from_secs(4));
    assert!(!is_on(&mut test));
}

/// A value that is not the one of now.
fn another(setting: &Setting, now: &Settings) -> serde_json::Value {
    use dinorex_ui::settings::list::Control;
    let now = setting.value(now).unwrap();
    match setting.control {
        Control::Switch => (now != true).into(),
        Control::Choices(choices) | Control::Colors(choices) => {
            let other = choices.iter().find(|choice| now != choice.name);
            other.unwrap().name.into()
        }
        Control::Number(range) if now == range.max => range.min.into(),
        Control::Number(range) => range.max.into(),
        Control::Share if now == 0.5 => 0.6.into(),
        Control::Share => 0.5.into(),
        Control::Theme { dark: true } => "Nord".into(),
        Control::Theme { dark: false } => "Solarized Light".into(),
        Control::Text
        | Control::Host
        | Control::Folder
        | Control::Shell
        | Control::Font
        | Control::FontStyle
        | Control::Fonts
        | Control::Words
        | Control::Buttons(_) => "true".into(),
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn every_setting_changes_and_comes_back(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    test.press("alt-d");
    // Nothing waits for the server: the other tests do.
    let run = |test: &mut Keyboard, call: Call| {
        let done = test.app.workspace(0, |workspace, window, cx| {
            actions::perform(workspace, &call, window, cx).is_ok()
        });
        assert!(done, "{call:?}");
        test.app.animate(0);
    };
    for setting in list::settings().filter(|setting| setting.is_ready()) {
        let name = setting.name;
        let change = Call {
            name: format!("client.setting.{name}").into(),
            args: Default::default(),
        };
        let value = match (setting.control, another(setting, &test.settings())) {
            (list::Control::Number(_), value) => dinorex_ui::number(value.as_f64().unwrap()),
            (_, value) => value,
        };
        run(&mut test, Call::from("client.settings").with("page", name));
        run(&mut test, change.clone().with("value", value.clone()));
        assert_eq!(setting.value(&test.settings()), Some(value), "{name}");
        run(&mut test, "client.settings".into());
        test.app
            .cx
            .update(|cx| dinorex_ui::reset_setting(name, cx))
            .unwrap();
        let default = setting.value(&Settings::default());
        assert_eq!(setting.value(&test.settings()), default, "{name}");
        test.app.animate(0);
    }
    test.app.rest();
    test.types_in_the_terminal("ok");
}

/// With a wrong file: the test does not write in the folder of the user.
#[gpui::test]
#[ignore = "needs the rex command"]
fn a_theme_is_dropped_on_the_settings(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let file = test.folder().join("Wrong");
    std::fs::write(&file, "background = nothing\n").unwrap();
    test.press("ctrl-,");
    test.draw();
    test.drop_files(&[file]);
    test.is_on_settings(Page::Themes);
    let problem = test.screen_of_settings(|screen, _| screen.problem.clone());
    assert!(problem.flatten().unwrap().contains("Wrong"));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_keyboard_stays_when_its_button_goes_away(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    test.app
        .change_settings(|settings| settings.tint_with_theme = true);
    // The button that resets a setting goes away once it has. It is a few steps after the search.
    for steps in 1..8 {
        test.app.workspace(0, |workspace, window, cx| {
            workspace.open_settings(None, window, cx);
            let screen = workspace.settings().unwrap().clone();
            screen.update(cx, |it, cx| it.search_for("tint with theme", window, cx));
        });
        test.draw();
        for _ in 0..steps {
            test.press("tab");
        }
        test.press("enter");
        test.draw();
        if !test.settings().tint_with_theme {
            break;
        }
    }
    assert!(!test.settings().tint_with_theme);
    test.press("escape");
    test.press("escape");
    assert_eq!(test.screen_of_settings(|_, _| ()), None);
    test.types_in_the_terminal("one");

    // The same over the panel, in the sheet of an action.
    test.perform(Call::from("client.settings").with("page", "shortcuts"));
    test.draw();
    test.press("ctrl-f");
    test.write("copy version");
    test.press("enter");
    test.draw();
    test.press("tab enter");
    test.draw();
    test.press("ctrl-alt-y");
    test.draw();
    test.press("enter");
    test.draw();
    assert!(test.shortcut("client.version.copy").is_some());
    // Change, then Remove.
    test.press("tab tab enter");
    test.draw();
    assert_eq!(test.shortcut("client.version.copy"), None);
    // The sheet, the text of the search, and the settings.
    test.press("escape");
    test.is_on_settings(Page::Shortcuts);
    test.press("escape");
    test.press("escape");
    assert_eq!(test.screen_of_settings(|_, _| ()), None);
    test.types_in_the_terminal("two");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_font_goes_on_moving_with_the_keys(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let fonts = |test: &mut Keyboard| test.settings().terminal_fallback_fonts;
    // The rows are a few steps after the search.
    for steps in 1..12 {
        test.app
            .change_settings(|settings| settings.terminal_fallback_fonts = "A, B, C, D".into());
        test.app.workspace(0, |workspace, window, cx| {
            workspace.open_settings(None, window, cx);
            let screen = workspace.settings().unwrap().clone();
            screen.update(cx, |it, cx| it.search_for("fallback fonts", window, cx));
        });
        test.draw();
        for _ in 0..steps {
            test.press("tab");
        }
        test.press("alt-down");
        test.draw();
        if fonts(&mut test) == "B, A, C, D" {
            break;
        }
    }
    test.press("alt-down");
    test.draw();
    test.press("alt-down");
    test.draw();
    assert_eq!(fonts(&mut test), "B, C, D, A");
    test.press("alt-up");
    test.draw();
    assert_eq!(fonts(&mut test), "B, C, A, D");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_closed_window_takes_its_try_with_it(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let shown = |test: &mut Keyboard| test.app.cx.update(|cx| Theme::get(cx).terminal.background);
    let before = shown(&mut test);
    let open = |test: &mut Keyboard| {
        test.app.run(0, "client.window.new");
        test.app.windows = test.app.cx.windows();
        test.app.rest();
        assert_eq!(test.app.windows.len(), 2);
    };
    let close = |test: &mut Keyboard| {
        test.app.workspace(1, |_, window, _| window.remove_window());
        test.app.rest();
        test.app.windows = test.app.cx.windows();
        assert_eq!(test.app.windows.len(), 1);
    };

    open(&mut test);
    test.app.workspace(1, |workspace, window, cx| {
        workspace.open_settings(None, window, cx);
        let theme = dinorex_ui::Themes::get(cx).find("Nord").unwrap().clone();
        let screen = workspace.settings().unwrap().clone();
        screen.update(cx, |screen, cx| screen.edit_theme(theme, window, cx));
    });
    assert_ne!(shown(&mut test), before);
    close(&mut test);
    assert_eq!(shown(&mut test), before, "the theme editor");

    open(&mut test);
    test.app.workspace(1, |workspace, window, cx| {
        actions::perform(workspace, &"client.theme.change".into(), window, cx).unwrap();
    });
    test.app.animate(1);
    test.app.key(1, "down");
    test.app.rest();
    assert_ne!(shown(&mut test), before, "a preview");
    close(&mut test);
    assert_eq!(shown(&mut test), before, "the palette");
}

/// The path is the one of a file on the other computer.
#[gpui::test]
#[ignore = "needs the rex command"]
fn nothing_is_made_for_a_file_that_is_not_there(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let file = test.folder().join("init.lua");
    std::fs::remove_file(&file).unwrap();
    test.app
        .cx
        .update(|cx| crate::settings::open_file(&file, cx));
    test.app.rest();
    assert!(!file.exists());
    assert_eq!(test.app.notice(0).as_deref(), Some("No File Yet"));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_files_of_another_computer_are_not_opened_here(cx: &mut TestAppContext) {
    let test = Keyboard::start_with("", 1, false, cx);
    let paths = test.app.cx.update(|cx| {
        let shortcuts = crate::keymap::get(cx);
        (shortcuts.config_path().cloned(), shortcuts.config_here(cx))
    });
    assert_eq!(paths, (Some(test.folder().join("init.lua")), None));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_menus_of_the_settings_and_of_the_buttons(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let choose = |test: &mut Keyboard, keys: &str| {
        test.draw();
        test.press(keys);
        test.draw();
    };
    let at = gpui::point(gpui::px(40.), gpui::px(40.));

    // The first line hides the button. Then it can be shown again, from the menu of another one.
    let open_buttons = |test: &mut Keyboard, button| {
        test.app.workspace(0, |workspace, window, cx| {
            let setting = "interface.panes.hidden_buttons";
            workspace.open_button_menu(setting, button, at, window, cx)
        });
    };
    open_buttons(&mut test, "zoom");
    choose(&mut test, "down enter");
    assert_eq!(test.settings().hidden_pane_buttons, "zoom");
    open_buttons(&mut test, "close");
    choose(&mut test, "down down enter");
    assert_eq!(test.settings().hidden_pane_buttons, "");
    test.types_in_the_terminal("one");

    test.press("ctrl-,");
    test.app.workspace(0, |workspace, window, cx| {
        workspace.open_setting_menu("terminal.cursor.style", at, window, cx)
    });
    choose(&mut test, "down enter");
    let copied = test.app.cx.read_from_clipboard().unwrap().text();
    let link = "rex://settings/terminal.cursor.style";
    assert_eq!(copied.as_deref(), Some(link));

    test.app.workspace(0, |workspace, window, cx| {
        workspace.open_theme_menu("Nord", at, window, cx)
    });
    choose(&mut test, "down enter");
    test.is_on_settings(Page::Themes);
    let has_editor = test.screen_of_settings(|screen, _| screen.editor.is_some());
    assert_eq!(has_editor, Some(true));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn stopping_the_server_asks_and_tells_why_not(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    test.perform(Call::from("dinorex.server.stop"));
    test.app.rest();
    let question = test.app.notice(0);
    assert_eq!(question.as_deref(), Some("Stop the Rex Server?"));
    assert!(test.app.state().is_connected());

    // The command only stops a server that it has started: the one of the test goes on.
    test.app.workspace(0, |workspace, _, cx| {
        let core = workspace.core().clone();
        core.update(cx, |core, cx| core.stop_server(cx))
    });
    let end = Instant::now() + PATIENCE;
    while test.app.notice(0).as_deref() != Some("Action Failed") {
        assert!(Instant::now() < end, "nothing tells why");
        test.app.rest();
    }
    assert!(test.app.state().is_connected());
}

/// The folder of a server that `rex server start` has started: it ends with the test.
struct Started(Server);

impl Started {
    fn rex(&self, command: &str) -> std::process::Command {
        let mut rex = std::process::Command::new("rex");
        let address = format!("unix://{}", self.0.socket().display());
        rex.args(["--server", &address, "server", command]);
        rex.stdout(std::process::Stdio::null());
        rex
    }
}

impl Drop for Started {
    fn drop(&mut self) {
        let _ = self
            .rex("stop")
            .stderr(std::process::Stdio::null())
            .status();
    }
}

/// The command keeps notes in the folders of the user, and the app gives it its own variables.
/// So this test runs again in another process, whose folders are private.
#[gpui::test]
#[ignore = "needs the rex command"]
fn a_server_that_stops_can_be_started_again(cx: &mut TestAppContext) {
    const PRIVATE: &str = "DINOREX_TEST_PRIVATE";
    const NAME: &str = "live::settings::a_server_that_stops_can_be_started_again";
    if std::env::var_os(PRIVATE).is_none() {
        let private = Server::prepare(&[]);
        let test = std::process::Command::new(std::env::current_exe().unwrap())
            .args([NAME, "--exact", "--ignored", "--nocapture"])
            .env_clear()
            .env(PRIVATE, "yes")
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("LANG", "C.UTF-8")
            .env("SHELL", "/bin/sh")
            .env("HOME", private.folder.join("home"))
            .env("XDG_RUNTIME_DIR", private.folder.join("run"))
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&test.stdout);
        let errors = String::from_utf8_lossy(&test.stderr);
        assert!(test.status.success(), "{said}{errors}");
        assert!(said.contains("1 passed"), "{said}");
        return;
    }

    let started = Started(Server::prepare(&[]));
    assert!(started.rex("start").status().unwrap().success());
    let rex = TestApp::other(&started.0);
    let (session, _) = session(&rex, 1);
    let mut app = TestApp::open(&started.0.socket(), vec![showing(&session)], cx);
    let change = |app: &mut TestApp, change: fn(&mut Core, &mut Context<Core>)| {
        app.workspace(0, |workspace, _, cx| {
            workspace.core().clone().update(cx, change);
        });
    };
    let line = |app: &mut TestApp| {
        let core = app.core.clone();
        core.read_with(app.cx, |core, _| crate::server_view::shown_line(core))
    };

    change(&mut app, Core::stop_server);
    let mut lines = Vec::new();
    let end = Instant::now() + PATIENCE;
    let stopped = ("The Rex server has stopped.".into(), Some("Start Server"));
    while lines.last() != Some(&stopped) {
        assert!(Instant::now() < end, "it only says {lines:?}");
        app.settle();
        // A short cut is not shown: that wait is on the clock of the tests.
        let clock = app.cx.executor();
        clock.advance_clock(Duration::from_millis(5));
        lines.extend(line(&mut app).filter(|line| lines.last() != Some(line)));
    }
    // Nothing on the way says that it starts.
    let wrong = |line: &(gpui::SharedString, _)| line.0.starts_with("Starting");
    assert!(!lines.iter().any(wrong), "{lines:?}");
    // It stays so: nothing starts it again by itself.
    app.rest_for(Duration::from_secs(2));
    assert_eq!(line(&mut app), Some(stopped));

    change(&mut app, Core::start_server);
    app.wait("the server", State::is_connected);
    assert_eq!(line(&mut app), None);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_documentation_opens_in_the_browser(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    test.perform(Call::from("dinorex.help"));
    // The test platform only notes the address.
    let address = test.app.cx.opened_url();
    assert!(address.is_some_and(|address| address.ends_with("/rex/docs")));
}

/// Two fingers go to the right over the panes of a window.
fn swipe(test: &mut Keyboard, window: gpui::WindowHandle<Shell>, alt: bool) -> bool {
    let middle = window.update(test.app.cx, |_, window, _| {
        window.refresh();
        gpui::Bounds::new(Default::default(), window.viewport_size()).center()
    });
    let position = middle.unwrap();
    test.app.rest();
    for x in [20., 40., 40.] {
        let event = gpui::ScrollEvent {
            position,
            delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(x), gpui::px(1.))),
            modifiers: gpui::Modifiers {
                alt,
                ..Default::default()
            },
            ..Default::default()
        };
        // The shell must be free: it hears the event.
        let window = gpui::AnyWindowHandle::from(window);
        window
            .update(test.app.cx, |_, window, cx| {
                window.dispatch_event(gpui::PlatformInput::Scroll(event), cx);
            })
            .unwrap();
    }
    // Longer than fingers that rest.
    std::thread::sleep(Duration::from_millis(300));
    test.draw();
    let is_folded = |shell: &mut Shell, _: &mut Window, cx: &mut Context<Shell>| {
        shell.workspace.read(cx).is_folded()
    };
    window.update(test.app.cx, is_folded).unwrap()
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_swipe_over_the_panes_folds_the_sidebar(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    test.app
        .change_settings(|settings| settings.toolbar_placement = ToolbarPlacement::Left);
    test.draw();
    let window = test.app.windows[0].downcast::<Shell>().unwrap();
    assert!(swipe(&mut test, window, false));
    assert!(!swipe(&mut test, window, false));
    assert!(
        !swipe(&mut test, window, true),
        "Alt leaves it to the program"
    );

    // A window made for one tab has no sidebar to fold, as the Quick Terminal.
    let (session, tab) = (test.session.clone(), test.tabs[0].clone());
    let torn = test.app.tear_off(&session, &tab);
    let torn = test.app.windows[torn].downcast::<Shell>().unwrap();
    assert!(!swipe(&mut test, torn, false));

    test.app
        .change_settings(|settings| settings.sidebar_swipe = SidebarSwipe::Off);
    test.draw();
    assert!(!swipe(&mut test, window, false));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_program_that_uses_the_mouse_has_the_swipe(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    test.app
        .change_settings(|settings| settings.toolbar_placement = ToolbarPlacement::Left);
    test.draw();
    let window = test.app.windows[0].downcast::<Shell>().unwrap();
    // It has the mouse, or the whole screen: the wheel is then arrows.
    for modes in ["?1003h\\033[?1006h", "?1049h"] {
        let program = format!("printf '\\033[{modes}'; exec cat -v");
        let spec = BlockSpec::command(&["sh", "-c", &program]);
        test.rex.new_window(&test.session, &spec, false).unwrap();
        test.app.rest();
        test.press("ctrl-shift-9");
        test.draw();
        assert!(!swipe(&mut test, window, false), "{modes}");
        if modes.starts_with("?1003h") {
            let text = test.text();
            assert!(text.contains("^[[<6"), "{text}");
        }
    }
}
