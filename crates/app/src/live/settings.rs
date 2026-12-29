//! The settings over the window: where the keys go, and what changes in the terminals.

use super::keys::Keyboard;
use super::*;
use crate::actions::Call;
use crate::settings::Screen;
use dinorex_ui::settings::ShownWhen;
use dinorex_ui::settings::list::{self, Page, Setting};
use dinorex_ui::{ColorScheme, Density, Theme};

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
    test.is_on_settings(Page::Interface);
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
        Control::Text | Control::Font => "true".into(),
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
