//! Files between this computer and the server, which is told to be on another one.

use super::keys::Keyboard;
use super::remote::ask;
use super::*;
use crate::actions::Call;
use crate::core::kinds::{BROWSER, VIEWER};
use crate::hosts;
use dinorex_ui::CALM;
use gpui::{ExternalPaths, FileDropEvent, MouseButton, PlatformInput, Point, px};
use gpui::{Modifiers, MouseDownEvent, MouseMoveEvent, MouseUpEvent};
use serde_json::json;

impl Keyboard<'_> {
    /// With a shell in the home folder, that has some files.
    pub fn with_files(same_computer: bool, cx: &mut TestAppContext) -> Keyboard<'_> {
        let mut test = Keyboard::start_with("", 1, same_computer, cx);
        let home = PathBuf::from(test.home());
        std::fs::create_dir_all(home.join("sub")).unwrap();
        std::fs::write(home.join("sub/inside.txt"), "inside\n").unwrap();
        for name in ["apple.txt", "banana.txt"] {
            std::fs::write(home.join(name), format!("this is {name}\n")).unwrap();
        }
        let home = test.home();
        test.open_type(SHELL_FLAVOR, "tab", json!({ "working_dir": home }));
        test.shows("$");
        test
    }

    pub fn input(&mut self, input: PlatformInput) {
        let window = self.app.windows[0];
        let dispatch = |_, window: &mut Window, cx: &mut gpui::App| {
            window.dispatch_event(input, cx);
        };
        window.update(self.app.cx, dispatch).unwrap();
        self.app.cx.run_until_parked();
    }

    /// The middle of the only pane.
    fn middle(&mut self) -> Point<gpui::Pixels> {
        self.app
            .workspace(0, |_, window, _| window.bounds().size.center())
    }

    /// Another program drops these files on the pane.
    pub fn drop_files(&mut self, paths: &[PathBuf]) {
        let position = self.middle();
        let paths = ExternalPaths(paths.to_vec().into());
        self.input(PlatformInput::FileDrop(FileDropEvent::Entered {
            position,
            paths,
        }));
        self.input(PlatformInput::FileDrop(FileDropEvent::Pending { position }));
        self.input(PlatformInput::FileDrop(FileDropEvent::Submit { position }));
        self.app.rest();
    }

    fn press_line(&mut self, text: &str) {
        let screen = self.screen();
        let row = screen.lines().position(|line| line.contains(text)).unwrap();
        let (terminal, window) = (self.terminal(), self.app.windows[0]);
        let position = window
            .update(self.app.cx, |_, _, cx| {
                terminal.read(cx).cell_center(4, row as u16).unwrap()
            })
            .unwrap();
        self.input(PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers: Modifiers::default(),
        }));
        self.input(PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position,
            click_count: 1,
            ..Default::default()
        }));
        self.app.rest();
    }

    fn move_away(&mut self) {
        let middle = self.middle();
        for step in 1..5 {
            self.input(PlatformInput::MouseMove(MouseMoveEvent {
                position: middle + gpui::point(px(0.), px(40. * step as f32)),
                pressed_button: Some(MouseButton::Left),
                modifiers: Modifiers::default(),
            }));
        }
    }

    fn release(&mut self) {
        let position = self.middle();
        self.input(PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position,
            ..Default::default()
        }));
        self.app.rest();
    }

    fn terminal(&mut self) -> Entity<dinorex_term_view::TerminalView> {
        self.app
            .workspace(0, |workspace, _, cx| workspace.terminal(cx).unwrap())
    }

    /// The files that the desktop has carried for the app, in all its drags.
    fn carried(&mut self) -> Vec<PathBuf> {
        let files = self.app.workspace(0, |_, window, _| window.dragged_files());
        files.into_iter().map(|(path, _)| path).collect()
    }

    /// The text of a file that was downloaded from this server, whatever the name it has.
    fn downloaded(&self, name: &str) -> Option<String> {
        let machines = self.folder().join("copies/downloads/dinorex");
        let machines = std::fs::read_dir(machines).unwrap().flatten();
        let mut copies = machines.map(|machine| std::fs::read_to_string(machine.path().join(name)));
        copies.find_map(Result::ok)
    }

    /// A file of this computer.
    fn ours(&self, name: &str, text: &str) -> PathBuf {
        let folder = self.folder().join("ours");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(name);
        std::fs::write(&path, text).unwrap();
        path
    }

    fn is_looking(&mut self) -> bool {
        self.app
            .workspace(0, |workspace, _, _| workspace.is_looking())
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn files_dropped_on_a_shell_go_to_its_folder(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_files(false, cx);
    let files = [
        test.ours("one.txt", "one"),
        test.ours("two words.txt", "two"),
    ];
    test.drop_files(&files);
    let home = PathBuf::from(test.home());
    let copied = std::fs::read_to_string(home.join("two words.txt"));
    assert_eq!(copied.unwrap(), "two");
    // What is typed next comes after the names.
    test.press("space e n d");
    let text = test.text();
    assert!(text.contains("one.txt") && text.ends_with(" end"), "{text}");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn only_the_user_pastes_a_file(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_files(false, cx);
    let file = test.ours("private.txt", "private");
    let copy = PathBuf::from(test.home()).join("private.txt");
    let write = |test: &mut Keyboard, item| test.app.cx.update(|cx| cx.write_to_clipboard(item));

    // A program of the server can write this.
    let address = format!("file://{}", file.display());
    write(&mut test, gpui::ClipboardItem::new_string(address.clone()));
    test.press("ctrl-shift-v");
    assert_eq!(test.text().replace('\n', ""), address);
    assert!(!copy.exists());

    // And this is a copy in a file manager.
    write(&mut test, crate::files::as_item(vec![file]));
    ask(&mut test, "pane.paste", json!({}), None).unwrap_err();
    test.app.rest();
    assert!(!copy.exists());
    test.press("ctrl-shift-v");
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), "private");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn files_dropped_on_the_file_browser_are_copied(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_files(false, cx);
    let home = test.home();
    test.open_type(BROWSER, "tab", json!({ "working_dir": home }));
    test.shows("apple.txt");
    let file = test.ours("new.txt", "new");
    test.drop_files(&[file]);
    test.shows("new.txt");
    assert!(Path::new(&home).join("new.txt").exists());
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn files_dropped_on_a_program_stay_out_of_its_folder(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_files(false, cx);
    test.press("c a t enter");
    test.app.rest_for(Duration::from_secs(1));
    let file = test.ours("one.txt", "one");
    test.drop_files(&[file]);
    // A long path is cut at the edge of the screen.
    let screen = test.screen().replace('\n', "");
    let uploads = test.folder().join("state/uploads");
    let start = screen.find(uploads.to_str().unwrap()).expect("no path");
    let path = screen[start..].trim();
    assert_eq!(std::fs::read_to_string(path).unwrap(), "one");
    assert!(!Path::new(&test.home()).join("one.txt").exists());
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_file_dropped_on_the_viewer_is_shown(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_files(false, cx);
    let path = format!("{}/apple.txt", test.home());
    test.open_type(VIEWER, "tab", json!({ "path": path }));
    test.shows("this is apple.txt");
    let file = test.ours("new.txt", "from the desktop");
    test.drop_files(&[file]);
    test.shows("from the desktop");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_file_of_the_server_is_downloaded_and_opened(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_files(false, cx);
    test.perform(Call::from("dinorex.file.download"));
    test.write("apple");
    test.press("enter");
    let copy = test.downloaded("apple.txt").expect("no copy");
    assert_eq!(copy, "this is apple.txt\n");
    let notice = test.app.notice(0);
    assert_eq!(notice.as_deref(), Some("Downloaded apple.txt"));
    test.press("o k");
    assert_eq!(test.text(), "ok");

    // In a file browser, it is the selected one.
    let home = test.home();
    test.open_type(BROWSER, "tab", json!({ "working_dir": home }));
    test.shows("banana.txt");
    test.press("j j");
    test.perform(Call::from("dinorex.file.download"));
    test.app.rest();
    let copy = test.downloaded("banana.txt").expect("no copy");
    assert_eq!(copy, "this is banana.txt\n");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn quitting_waits_for_the_copies(cx: &mut TestAppContext) {
    let test = Keyboard::with_files(false, cx);
    let rex = test
        .app
        .core
        .read_with(test.app.cx, |core, _| core.rex().clone());
    assert!(rex.state().is_connected());
    test.app.cx.quit();
    // `Rex::close` stops them, and returns once they left nothing behind.
    assert_eq!(rex.state().connection, ConnectionState::Closed);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_folder_of_the_server_opens_in_a_pane(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_files(false, cx);
    let folder = Path::new(&test.home()).join("sub");
    test.app.workspace(0, |workspace, _, cx| {
        let place = crate::files::Place::current(workspace, cx).unwrap();
        workspace.open_in_app(&place, &folder, cx);
    });
    test.app.rest_for(Duration::from_secs(1));
    assert!(!test.folder().join("downloads/sub").exists());
    assert_eq!(test.panes().0.len(), 2);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_file_opens_without_its_pane(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_files(false, cx);
    let home = test.home();
    let script = Path::new(&home).join("run.desktop");
    std::fs::write(&script, "[Desktop Entry]\n").unwrap();
    let place = test.app.workspace(0, |workspace, _, cx| {
        crate::files::Place::current(workspace, cx).unwrap()
    });
    // Its tab is not the one on screen any more.
    test.open_type(BROWSER, "tab", json!({ "working_dir": home }));
    test.shows("apple.txt");
    let mut open = |path: &Path| {
        test.app.workspace(0, |workspace, _, cx| {
            workspace.open_in_app(&place, path, cx)
        });
        test.app.rest();
        test.app.notice(0)
    };
    let notice = open(&Path::new(&home).join("apple.txt"));
    assert_eq!(notice.as_deref(), Some("Opened apple.txt"));
    let notice = open(&script);
    assert_eq!(notice.as_deref(), Some("run.desktop Could Run Commands"));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn open_file_shows_it_in_a_pane(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_files(true, cx);
    test.perform(Call::from("dinorex.file.open"));
    test.write("banana");
    test.press("enter");
    test.app.rest_for(Duration::from_secs(1));
    assert_eq!(test.panes().0.len(), 2);
    let flavor = test
        .app
        .workspace(0, |workspace, _, cx| workspace.current_block(cx).unwrap());
    assert_eq!(flavor.flavor, VIEWER);
    test.shows("this is banana.txt");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_file_is_dragged_out_of_the_browser(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_files(true, cx);
    let home = test.home();
    test.open_type(BROWSER, "tab", json!({ "working_dir": home }));
    test.shows("apple.txt");
    test.press_line("apple.txt");
    test.move_away();
    test.app.rest();
    assert_eq!(test.carried(), [Path::new(&home).join("apple.txt")]);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_file_dragged_from_another_computer_is_copied_first(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_files(false, cx);
    let home = test.home();
    test.open_type(BROWSER, "tab", json!({ "working_dir": home }));
    test.shows("apple.txt");
    test.press_line("apple.txt");
    test.move_away();
    test.app.rest();
    let carried = test.carried();
    let [copy] = &carried[..] else {
        panic!("{carried:?}");
    };
    let text = std::fs::read_to_string(copy).unwrap();
    assert_eq!(text, "this is apple.txt\n");
    assert!(copy.starts_with(test.folder().join("copies/drags")));
    test.release();

    // Back on a terminal of its own machine, its path is enough.
    test.open_type(SHELL_FLAVOR, "tab", json!({ "working_dir": home }));
    test.shows("$");
    test.drop_files(&carried);
    let text = test.text();
    assert_eq!(text.trim(), format!("{home}/apple.txt"));
}

/// Through this computer: the two servers do not know each other.
#[gpui::test]
#[ignore = "needs the rex command"]
fn a_file_is_dragged_from_a_computer_to_another(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_files(false, cx);
    let home = test.home();
    test.open_type(BROWSER, "tab", json!({ "working_dir": home }));
    test.shows("apple.txt");
    let bench = Server::start();
    let folder = bench.folder.join("home/project");
    std::fs::create_dir_all(&folder).unwrap();
    let there = TestApp::other(&bench);
    session(&there, 1);
    let host = test.app.add_host("Bench", &bench.socket());
    test.app
        .wait_host(&host, "the connection", hosts::HostStatus::is_connected);
    test.press("escape");

    test.press_line("apple.txt");
    test.move_away();
    test.app.rest();
    let carried = test.carried();
    test.release();
    test.app.enter(&host);
    test.rex = there;

    test.open_type(SHELL_FLAVOR, "tab", json!({ "cwd": folder }));
    test.shows("$");
    test.drop_files(&carried);
    assert_eq!(test.text().trim(), "./apple.txt");
    let arrived = std::fs::read_to_string(folder.join("apple.txt")).unwrap();
    assert_eq!(arrived, "this is apple.txt\n");

    std::fs::remove_file(folder.join("apple.txt")).unwrap();
    test.open_type(BROWSER, "tab", json!({ "working_dir": folder }));
    test.app.rest_for(Duration::from_secs(1));
    test.drop_files(&carried);
    test.shows("apple.txt");
    assert!(folder.join("apple.txt").exists());
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn each_drag_gives_the_file_of_now(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_files(false, cx);
    let home = test.home();
    test.open_type(BROWSER, "tab", json!({ "working_dir": home }));
    test.shows("apple.txt");
    let mut drag = |text: &str| {
        std::fs::write(Path::new(&home).join("apple.txt"), text).unwrap();
        test.press_line("apple.txt");
        test.move_away();
        test.app.rest();
        let copy = test.carried().pop().unwrap();
        test.release();
        (std::fs::read_to_string(&copy).unwrap(), copy)
    };
    let (first, copy) = drag("one");
    // Someone writes in the first copy.
    std::fs::write(&copy, "mine").unwrap();
    let (second, _) = drag("two");
    assert_eq!((first.as_str(), second.as_str()), ("one", "two"));
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), "mine");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_drag_ends_with_its_window(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_files(false, cx);
    let home = test.home();
    test.open_type(BROWSER, "tab", json!({ "working_dir": home }));
    test.shows("apple.txt");
    let screen = test.screen();
    let row = |name: &str| screen.lines().position(|line| line.contains(name)).unwrap();
    let rows = [row("apple.txt"), row("banana.txt")];
    test.app.workspace(0, |workspace, window, cx| {
        let place = crate::files::Place::current(workspace, cx).unwrap();
        let rex = workspace.core().read(cx).rex().clone();
        let under = |row: usize| {
            let (x, y) = (4, row as u16);
            rex.drag(&place.session, &place.block, Cell { x, y })
        };
        let items = rows.map(|row| under(row).wait().unwrap()).concat();
        assert_eq!(items.len(), 2);
        workspace.drag_out(place, items, window, cx);
        window.remove_window();
    });
    test.app.rest();
    let copies = test.app.cx.update(|cx| crate::files::copies(cx).clone());
    let is_copying = copies.read_with(test.app.cx, |copies, _| !copies.running().is_empty());
    assert!(!is_copying);
    let drags = std::fs::read_dir(test.folder().join("copies/drags")).unwrap();
    assert_eq!(drags.count(), 0);
}

fn look_at_links(same_computer: bool, cx: &mut TestAppContext) {
    let mut test = Keyboard::with_files(same_computer, cx);
    test.press("l s enter");
    test.shows("banana.txt");
    test.press("ctrl-shift-y");
    test.app.rest();
    test.app.animate(0);
    assert!(test.is_looking());
    // It takes the keys, and gives none to the shell.
    test.press("right left j");
    test.press("escape");
    assert!(!test.is_looking());
    test.press("o k");
    assert_eq!(test.text(), "ok");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn quick_look_gives_the_keyboard_back(cx: &mut TestAppContext) {
    look_at_links(true, cx);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn quick_look_shows_the_files_of_another_computer(cx: &mut TestAppContext) {
    look_at_links(false, cx);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn quick_look_does_not_take_an_enter_of_the_terminal(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_files(true, cx);
    test.press("l s enter");
    test.shows("banana.txt");
    test.press("ctrl-shift-y");
    test.app.rest();
    test.app.animate(0);
    test.press("enter");
    assert!(test.is_looking());
    test.app.rest_for(CALM + Duration::from_millis(100));
    test.press("enter");
    assert!(!test.is_looking());
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_late_quick_look_leaves_the_user_alone(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_files(true, cx);
    let home = test.home();
    test.press("l s enter");
    test.shows("banana.txt");
    let left = test.terminal();
    test.open_type(SHELL_FLAVOR, "tab", json!({ "working_dir": home }));
    let look = |_, window: &mut Window, cx: &mut gpui::App| {
        left.update(cx, |left, cx| left.preview_links(window, cx));
    };
    test.app.windows[0].update(test.app.cx, look).unwrap();
    test.app.rest();
    assert!(!test.is_looking());
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_file_browser_shows_its_selection(cx: &mut TestAppContext) {
    let mut test = Keyboard::with_files(false, cx);
    let home = test.home();
    test.open_type(BROWSER, "tab", json!({ "working_dir": home }));
    test.shows("apple.txt");
    test.press("ctrl-shift-y");
    test.app.rest();
    test.app.animate(0);
    assert!(test.is_looking());
    test.press("space");
    assert!(!test.is_looking());
}
