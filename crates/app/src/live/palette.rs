//! The palette and its pages, from the keyboard to what they do. After each one, what is typed
//! must arrive in the terminal that has the focus.

use super::keys::Keyboard;
use super::*;
use dinorex_ui::CALM;
use dinorex_ui::picker::{Heading, Item, Page};
use gpui::{EntityInputHandler, Focusable, Modifiers, MouseButton, Point, px};
use gpui_base::input::InputState;
use rex_client::{Origin, Update};
use serde_json::json;

impl Keyboard<'_> {
    /// The page on screen.
    fn page(&mut self) -> Option<Page> {
        self.app.workspace(0, |workspace, _, cx| {
            let (picker, _) = workspace.picker()?;
            Some(picker.read(cx).page().clone())
        })
    }

    #[track_caller]
    fn is_on(&mut self, page: &str) {
        let shown = self.page().map(|page| page.id);
        assert_eq!(shown.as_deref(), Some(page));
    }

    /// The layout of the tab, with the size of each side.
    fn layout(&mut self) -> String {
        self.app.workspace(0, |workspace, _, cx| {
            let session = workspace.session(cx).unwrap();
            let tab = workspace.tab(&session).unwrap();
            format!("{:?}", tab.tiled().unwrap().layout)
        })
    }

    #[track_caller]
    fn is_on_question(&mut self) {
        let page = self.page().expect("a question is open");
        assert_eq!(page.title.as_deref(), Some("Name"));
    }

    #[track_caller]
    fn item(&mut self, id: &str) -> Item {
        let page = self.page().expect("a page is open");
        let mut items = page.sections.into_iter().flat_map(|section| section.items);
        let found = items.find(|item| item.id == id);
        found.unwrap_or_else(|| panic!("there is no {id}"))
    }

    fn titles(&mut self) -> Vec<String> {
        let page = self.page().expect("a page is open");
        let items = page.sections.iter().flat_map(|section| &section.items);
        items.map(|item| item.title.to_string()).collect()
    }

    /// Types text in what has the focus.
    pub fn write(&mut self, text: &str) {
        let window = self.app.windows[0];
        self.app.cx.simulate_input(window, text);
        self.app.rest();
    }

    /// Nothing is open, and the focused terminal gets what is typed.
    #[track_caller]
    pub fn types_in_the_terminal(&mut self, word: &str) {
        assert_eq!(self.page().map(|page| page.id), None);
        self.write(word);
        let text = self.text();
        assert!(text.ends_with(word), "{word} is not in {text:?}");
        self.press("enter");
    }

    pub fn click(&mut self, at: Point<gpui::Pixels>) {
        let window = self.app.windows[0];
        let mut cx = gpui::VisualTestContext::from_window(window, self.app.cx);
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        self.app.rest();
    }

    /// Types when the user has seen the question.
    fn answer(&mut self, keys: &str) {
        self.app.rest_for(CALM);
        self.press(keys);
    }

    fn wait_for_question(&mut self) {
        let end = Instant::now() + PATIENCE;
        while self.page().is_none() {
            assert!(Instant::now() < end, "no question came");
            self.app.settle();
        }
    }

    fn label(&mut self) -> String {
        let session = self.session.clone();
        let state = self.app.state();
        state.session(&session).unwrap().label.clone()
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_palette_runs_actions_and_gives_the_keyboard_back(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 2, cx);
    test.press("ctrl-shift-p");
    test.is_on("commands");
    let titles = test.titles();
    let first = [
        "Change Session…",
        "Rename Session",
        "Rename Tab",
        "New Session",
        "New Tab",
    ];
    assert_eq!(titles[..5], first);
    // One for each side is enough, and what only makes sense as a shortcut is not there.
    assert!(!titles.contains(&"Split Pane".to_owned()));
    assert!(!titles.contains(&"Command Palette".to_owned()));
    assert_eq!(
        test.item("action:client.tab.new").shortcut.as_deref(),
        Some("Alt+T")
    );
    let zoom = test.item("action:pane.zoom");
    assert_eq!(
        zoom.disabled.as_deref(),
        Some("There is no other pane in this tab.")
    );
    let page = test.page().unwrap();
    let is_tabs = |heading: &Heading| matches!(heading, Heading::Text(title) if title == "Tabs");
    let mut sections = page.sections.iter();
    let tabs = sections.find(|section| is_tabs(&section.heading));
    assert_eq!(tabs.unwrap().items.len(), 2);

    test.press("escape");
    test.types_in_the_terminal("escaped");
    test.press("ctrl-shift-p ctrl-shift-p");
    test.types_in_the_terminal("toggled");

    test.press("ctrl-shift-p");
    test.write("split pane right");
    test.press("enter");
    assert_eq!(test.panes().0.len(), 2);
    test.types_in_the_terminal("split");
    // Shortcuts that do something else wait.
    test.press("ctrl-shift-p alt-t escape");
    assert_eq!(
        test.app
            .state()
            .session(&test.session)
            .unwrap()
            .windows
            .len(),
        2
    );

    // A dimmed one says why and stays.
    test.press("ctrl-shift-p");
    test.write("exit all modes");
    test.press("enter");
    test.is_on("commands");
    test.press("escape");
    // A click outside closes it, and reaches what is under it: another pane, then this one.
    let (_, focused) = test.panes();
    test.press("ctrl-shift-p");
    test.app.animate(0);
    test.click(gpui::point(px(300.), px(620.)));
    assert_ne!(test.panes().1, focused);
    test.types_in_the_terminal("clicked");
    test.press("ctrl-shift-p");
    test.app.animate(0);
    test.click(gpui::point(px(300.), px(620.)));
    test.types_in_the_terminal("again");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn an_action_that_needs_a_value_asks_for_it(cx: &mut TestAppContext) {
    let init = r#"
        rex.action{ name = "greet", title = "Greet", args = {
            type = "object", required = { "who", "loud" },
            properties = { who = { type = "string", enum = { "ada", "bob" } }, loud = { type = "boolean" } },
        }, run = function(ctx, args)
            if args.who == "bob" and args.loud then
                rex.client.queue("pane.split", { direction = "right" })
            end
        end }
    "#;
    let mut test = Keyboard::start(init, 2, cx);
    test.press("ctrl-shift-p");
    test.write("greet");
    test.press("enter");
    test.is_on("argument:who");
    assert_eq!(test.titles(), ["Ada", "Bob"]);
    test.press("down enter");
    test.is_on("argument:loud");
    test.press("escape");
    test.is_on("argument:who");
    test.press("down enter enter");
    assert_eq!(test.panes().0.len(), 2);
    test.types_in_the_terminal("greeted");

    test.press("ctrl-shift-p");
    test.write("go to tab");
    test.press("enter");
    test.is_on("argument:index");
    test.write("two");
    test.press("enter");
    test.is_on("argument:index");
    test.press("ctrl-a");
    test.write("2");
    test.press("enter");
    let second = test.tabs[1].clone();
    assert_eq!(test.app.tab(0), Some(second));
    test.types_in_the_terminal("moved");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn names_are_changed_in_the_palette(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    test.press("ctrl-shift-p");
    test.write("rename session");
    test.press("enter");
    test.is_on("rename");
    test.write("work");
    test.press("enter");
    assert_eq!(test.label(), "work");
    test.types_in_the_terminal("renamed");
    // Escape goes back to the commands, then closes.
    test.press("ctrl-shift-p");
    test.write("rename tab");
    test.press("enter escape");
    test.is_on("commands");
    test.press("escape");
    test.types_in_the_terminal("back");
    // Alone, the page of a menu closes at once.
    test.app.run(0, "pane.rename");
    test.is_on("rename");
    test.write("logs");
    test.press("enter");
    let state = test.app.state();
    let tab = &state.session(&test.session).unwrap().windows[0];
    let pane = tab.blocks().next().unwrap().clone();
    let title = test
        .app
        .core
        .read_with(test.app.cx, |core, _| core.block_title(&pane));
    assert_eq!(title.text, "logs");
    test.app.run(0, "pane.rename");
    test.press("backspace enter");
    let pane = test.app.state().session(&test.session).unwrap().windows[0].clone();
    let pane = pane.blocks().next().unwrap().clone();
    let title = test
        .app
        .core
        .read_with(test.app.cx, |core, _| core.block_title(&pane));
    assert_ne!(title.text, "logs");
    test.types_in_the_terminal("done");
}

/// A title that the user did not change goes on following the program.
#[gpui::test]
#[ignore = "needs the rex command"]
fn a_name_that_is_not_changed_is_not_kept(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let pane = test.panes().1;
    // `cat` writes back what sets the title.
    let set_title = |test: &mut Keyboard, title: &str| {
        let text = Input::Text(format!("\x1b]2;{title}\x07\n"));
        test.rex.input(&test.session, &pane, &text).unwrap();
        test.app.rest();
    };
    let title = |test: &mut Keyboard| {
        let session = test.session.clone();
        let state = test.app.state();
        let block = state
            .session(&session)
            .unwrap()
            .block(&pane)
            .unwrap()
            .clone();
        let core = &test.app.core;
        core.read_with(test.app.cx, |core, _| {
            core.block_title(&block).text.to_string()
        })
    };
    set_title(&mut test, "one");
    test.app.run(0, "pane.rename");
    test.is_on("rename");
    set_title(&mut test, "two");
    test.press("enter");
    assert_eq!(title(&mut test), "two");
    set_title(&mut test, "three ");
    test.app.run(0, "pane.rename");
    test.press("enter");
    set_title(&mut test, "four");
    assert_eq!(title(&mut test), "four");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn sessions_are_chosen_or_created_by_name(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let shown = |test: &mut Keyboard| {
        let state = test.app.state();
        let id = test
            .app
            .workspace(0, |workspace, _, _| workspace.session_id().cloned());
        state.session(&id.unwrap()).unwrap().label.clone()
    };
    let first = shown(&mut test);
    test.press("alt-k");
    test.write("docs");
    test.press("enter");
    assert_eq!(shown(&mut test), "docs");
    test.types_in_the_terminal("created");
    test.press("alt-k ctrl-1");
    assert_eq!(shown(&mut test), first);
    test.types_in_the_terminal("chosen");
    // The shortcut of New Session takes the typed name.
    test.press("alt-k");
    test.write("notes");
    test.press("alt-n");
    assert_eq!(shown(&mut test), "notes");
    test.types_in_the_terminal("named");
    test.press("alt-k");
    let page = test.page().unwrap();
    assert_eq!(page.sections[1].items[0].title, "New Session");
    test.press("ctrl-shift-enter");
    assert_eq!(test.app.window_count(), 2);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn go_to_anything_finds_panes(cx: &mut TestAppContext) {
    let mut test = Keyboard::start(r#"rex.bind("switcher/j", "client.list.next")"#, 2, cx);
    test.press("alt-d");
    let (panes, focused) = test.panes();
    let other = panes.iter().find(|pane| **pane != focused).unwrap().clone();
    test.app.run(0, "client.tab.next");
    test.app.rest();
    test.press("alt-p");
    test.is_on("go-to");
    assert!(test.item(&format!("tab:{}", test.tabs[1])).checked);
    let id = format!("pane:{other}");
    test.item(&id);
    // `j` is a shortcut of this list only.
    let selected = |test: &mut Keyboard| {
        test.app.workspace(0, |workspace, _, cx| {
            let (picker, _) = workspace.picker().unwrap();
            picker.read(cx).text().to_string()
        })
    };
    test.write("j");
    assert_eq!(selected(&mut test), "");
    test.write(other.as_str());
    test.press("enter");
    assert_eq!(test.panes().1, other);
    test.types_in_the_terminal("there");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn go_to_anything_has_three_lists(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 3, cx);
    let created = test.rex.create_session(Some("other"), &cat());
    created.wait().unwrap();
    test.app.rest();
    test.comes_to_the_front();
    // The last visited tab comes just after this one.
    test.app.run(0, "client.tab.previous");
    test.app.run(0, "client.tab.next");
    test.app.rest();
    test.press("alt-p");
    let page = test.page().unwrap();
    assert_eq!(page.scopes.len(), 3);
    let ids = page.sections[0]
        .items
        .iter()
        .map(|item| item.id.to_string());
    let ids: Vec<_> = ids.collect();
    let expected = [0, 2, 1].map(|tab| format!("tab:{}", test.tabs[tab]));
    assert_eq!(ids, expected);
    test.press("ctrl-1");
    assert_eq!(test.titles().len(), 2);
    test.press("ctrl-3");
    assert_eq!(test.titles(), Vec::<String>::new());
    test.press("ctrl-2 down enter");
    assert_eq!(test.app.tab(0), Some(test.tabs[2].clone()));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn panes_and_tabs_are_sent_elsewhere(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 2, cx);
    test.press("alt-d");
    let (_, pane) = test.panes();
    test.app.run(0, "pane.move_to_tab");
    test.is_on("pane-to-tab");
    let second = test.tabs[1].clone();
    assert!(test.item("new").disabled.is_none());
    test.press("down enter");
    assert_eq!(test.app.tab(0), Some(second.clone()));
    let (panes, focused) = test.panes();
    assert_eq!((panes.len(), focused), (2, pane));
    test.types_in_the_terminal("moved");

    let created = test.rex.create_session(Some("other"), &cat());
    let other = created.wait().unwrap();
    test.app.rest();
    test.app.run(0, "dinorex.tab.move_to_session");
    test.is_on("tab-to-session");
    test.press("enter");
    let state = test.app.state();
    assert!(state.session(&other).unwrap().window(&second).is_some());
    test.types_in_the_terminal("sent");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn folders_and_paths_come_from_the_server(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let folder = test.folder().join("files");
    for name in ["alpha", "beta it's", ".hidden"] {
        std::fs::create_dir_all(folder.join(name)).unwrap();
    }
    std::fs::write(folder.join("alps.txt"), "").unwrap();
    let path = folder.display().to_string();

    test.press("ctrl-shift-g");
    test.is_on("folder");
    test.write(&format!("{path}/"));
    let titles = test.titles();
    assert_eq!(titles[1..], ["alpha", "beta it's"]);
    test.write("al");
    assert_eq!(test.titles(), ["alpha"]);
    test.press("alt-enter");
    let copied = test.app.cx.read_from_clipboard();
    let copied = copied.and_then(|item| item.text());
    assert_eq!(copied, Some(format!("{path}/alpha")));
    test.types_in_the_terminal("copied");
    test.press("ctrl-shift-g");
    test.write(&format!("{path}/al"));
    test.press("tab");
    assert_eq!(test.titles().len(), 1);
    test.press("enter");
    let tabs = test
        .app
        .state()
        .session(&test.session)
        .unwrap()
        .windows
        .len();
    assert_eq!(tabs, 2);
    test.types_in_the_terminal("inside");
    test.app.run(0, "client.tab.previous");

    test.press("ctrl-alt-i");
    test.is_on("insert-path");
    test.write(&format!("{path}/al"));
    assert_eq!(test.titles(), ["alpha", "alps.txt"]);
    test.press("down enter");
    test.types_in_the_terminal("+");
    // The word that was started is completed.
    test.write(&format!("{path}/be"));
    test.press("ctrl-alt-i");
    assert!(test.titles().contains(&"beta it's".to_owned()));
    let recent = format!("recent:{path}/alps.txt");
    let page = test.page().unwrap();
    let is_there = |page: &Page| {
        let mut items = page.sections.iter().flat_map(|section| &section.items);
        items.any(|item| item.id == *recent)
    };
    assert!(!is_there(&page));
    test.press("enter");
    let text = test.text();
    assert!(text.ends_with(r"/files/beta it'\''s'"), "{text}");
    test.press("ctrl-u ctrl-alt-i");
    let page = test.page().unwrap();
    assert!(is_there(&page));
    test.press("down shift-delete");
    let page = test.page().unwrap();
    assert!(!is_there(&page));
    test.press("escape");
    test.types_in_the_terminal("end");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_path_with_hidden_characters_goes_nowhere(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let folder = test.folder().join("files");
    std::fs::create_dir_all(folder.join("a\u{202e}b/inside")).unwrap();
    let path = folder.display().to_string();
    let hidden = Some("The path has hidden characters.");
    let before = test.app.cx.read_from_clipboard();
    for keys in ["ctrl-shift-g", "ctrl-alt-i"] {
        test.press(keys);
        test.write(&format!("{path}/a"));
        // Neither Tab nor Enter goes on with it.
        test.press("tab enter");
        let items = test.page().unwrap().sections;
        let item = &items.last().unwrap().items[0];
        assert_eq!(item.disabled.as_deref(), hidden, "{keys}");
        // Nor does what is inside, when it is written or pasted.
        test.press("ctrl-a");
        test.write(&format!("{path}/a\u{202e}b/in"));
        let items = test.page().unwrap().sections;
        let item = &items.last().unwrap().items[0];
        assert_eq!((&*item.title, item.disabled.as_deref()), ("inside", hidden));
        test.press("enter alt-enter");
        assert!(test.page().is_some());
        test.press("escape");
    }
    assert_eq!(test.app.cx.read_from_clipboard(), before);
    test.types_in_the_terminal("nothing");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn scripts_ask_and_get_answers(cx: &mut TestAppContext) {
    let init = r#"
        rex.action{ name = "one", title = "One", run = function(ctx, args)
            local answer = rex.ui.input({ title = "Name", placeholder = "Your name", value = "ada", confirm = "Say" })
            if answer then rex.session.set_label{ label = answer } end
        end }
        rex.action{ name = "two", title = "Two", run = function(ctx, args)
            local answer = rex.ui.pick({ title = "Which", multiple = true, items = {
                { id = "a", title = "A", icon = "star" }, { id = "b", icon = "unheard-of", selected = true }, { id = "c" },
            } })
            if answer then rex.session.set_label{ label = table.concat(answer, "+") } end
        end }
        rex.action{ name = "busy", title = "Busy", run = function(ctx, args)
            local answer, why = rex.ui.input({ title = "Second" })
            return why
        end }
        rex.action{ name = "three", title = "Three", run = function(ctx, args)
            local answer = rex.ui.pick({ title = "Branch", allow_other = true, items = { "main", "dev" }, timeout = 1 })
            if answer then rex.session.set_label{ label = answer } end
        end }
        rex.bind("alt+1", "one") rex.bind("alt+2", "two") rex.bind("alt+3", "three")
    "#;
    let mut test = Keyboard::start(init, 1, cx);
    test.press("alt-1");
    let page = test.page().unwrap();
    assert_eq!((page.title.as_deref(), &*page.text), (Some("Name"), "ada"));
    test.answer("enter");
    assert_eq!(test.label(), "ada");
    test.types_in_the_terminal("answered");
    test.press("alt-1");
    test.press("escape");
    assert_eq!(test.label(), "ada");
    test.types_in_the_terminal("cancelled");

    test.press("alt-2");
    assert!(test.item("b").checked);
    assert_eq!(test.item("c").title, "c");
    test.answer("enter ctrl-enter");
    assert_eq!(test.label(), "a+b");
    test.types_in_the_terminal("ticked");

    // The server refuses a second question while one is open. The first one stays.
    test.press("alt-1");
    let first = test.page().unwrap().id;
    let pane = test.panes().1;
    let session = test.session.clone();
    let (args, place) = (Default::default(), Some((&session, &pane)));
    let refused = test.rex.run_action("busy", &args, Origin::Api, place);
    assert_eq!(refused.wait().unwrap().result, "busy");
    test.app.rest();
    assert_eq!(test.page().unwrap().id, first);
    // Over the palette, it goes back there.
    test.press("escape");
    test.press("ctrl-shift-p");
    let asked = test.rex.run_action("one", &args, Origin::Api, place);
    test.app.rest();
    assert_eq!(test.page().unwrap().title.as_deref(), Some("Name"));
    test.press("escape");
    asked.wait().unwrap();
    test.is_on("commands");
    test.press("escape");
    test.types_in_the_terminal("both");

    // Another app answers.
    let options = Options {
        address: test.socket().into(),
        ..Options::default()
    };
    let (other, mut updates) = Rex::start(options).unwrap();
    test.app.rest();
    test.press("alt-1");
    assert!(test.page().is_some());
    let call_id = loop {
        if let Some(Update::Prompt(prompt)) = updates.blocking_recv() {
            break prompt.call_id;
        }
    };
    let answer = json!({"text": "elsewhere"});
    other.answer(&call_id, Ok(answer)).wait().unwrap();
    test.app.rest();
    assert_eq!(test.label(), "elsewhere");
    test.types_in_the_terminal("other");

    // It ends by itself.
    test.press("alt-3");
    if let Some(page) = test.page() {
        assert_eq!(page.title.as_deref(), Some("Branch"));
    }
    test.app.rest_for(Duration::from_millis(1500));
    test.types_in_the_terminal("late");
}

/// Another app or a script can show another tab while the palette is open.
#[gpui::test]
#[ignore = "needs the rex command"]
fn a_command_is_about_what_was_there_when_the_palette_opened(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 2, cx);
    let count = |test: &mut Keyboard, tab: usize| {
        let state = test.app.state();
        let session = state.session(&test.session).unwrap();
        session
            .window(&test.tabs[tab])
            .map(|tab| tab.blocks().count())
    };
    let show = |test: &mut Keyboard, tab: usize| {
        let shown = test.rex.focus_window(&test.session, &test.tabs[tab]);
        shown.unwrap();
        test.app.rest();
        assert_eq!(test.app.tab(0).as_ref(), Some(&test.tabs[tab]));
    };
    show(&mut test, 0);
    test.press("ctrl-shift-p");
    show(&mut test, 1);
    test.write("split pane right");
    test.press("enter");
    assert_eq!(
        [count(&mut test, 0), count(&mut test, 1)],
        [Some(2), Some(1)]
    );

    show(&mut test, 0);
    test.press("ctrl-shift-p");
    let none = Duration::ZERO;
    let closed = test.rex.close_window(&test.session, &test.tabs[0], none);
    closed.unwrap();
    test.app.rest();
    test.write("split pane right");
    test.press("enter");
    // The palette stays, and says why.
    test.is_on("commands");
    assert_eq!([count(&mut test, 0), count(&mut test, 1)], [None, Some(1)]);
    // What needs no pane still runs.
    test.press("ctrl-a");
    test.write("toggle sidebar");
    test.press("enter");
    test.types_in_the_terminal("gone");
}

const ASKS: &str = r#"
    rex.action{ name = "one", title = "Ask a Name", run = function(ctx, args)
        local name = rex.ui.input({ title = "Name", value = "ada" })
        if name then rex.session.set_label{ label = name } end
    end }
    rex.bind("alt+1", "one")
"#;

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_question_does_not_take_the_enter_of_the_shell(cx: &mut TestAppContext) {
    let mut test = Keyboard::start(ASKS, 1, cx);
    let label = test.label();
    test.app.key(0, "alt-1");
    test.wait_for_question();
    let asked_by = test.page().unwrap().note;
    assert_eq!(asked_by.as_deref(), Some("Asked by Ask a Name"));
    // The user types a command and has not seen it.
    test.press("l s enter");
    test.is_on_question();
    assert_eq!(test.label(), label);
    test.answer("ctrl-a b o enter");
    assert_eq!(test.label(), "bo");
    test.types_in_the_terminal("answered");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_question_is_answered_once(cx: &mut TestAppContext) {
    let mut test = Keyboard::start(ASKS, 1, cx);
    for keys in ["enter enter", "enter escape"] {
        test.press("alt-1");
        // Both before the server can say anything.
        test.answer(keys);
        assert_eq!(test.label(), "ada");
        assert_eq!(test.app.notice(0), None, "{keys}");
        test.types_in_the_terminal("once");
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_question_waits_for_the_one_before_closing(cx: &mut TestAppContext) {
    let mut test = Keyboard::start(ASKS, 2, cx);
    let ask = |test: &mut Keyboard| {
        let (args, pane) = (Default::default(), test.panes().1);
        let place = Some((&test.session, &pane));
        let asked = test.rex.run_action("one", &args, Origin::Api, place);
        test.app.rest();
        asked
    };
    test.app
        .change_settings(|settings| settings.confirm_close = ConfirmClose::Always);
    let card = |test: &mut Keyboard| {
        let card = |workspace: &mut Workspace| workspace.close_card().is_some();
        test.app.workspace(0, |workspace, _, _| card(workspace))
    };
    test.app.run(0, "pane.close");
    let _first = ask(&mut test);
    assert!(card(&mut test));
    assert_eq!(test.page().map(|page| page.id), None);
    test.app.animate(0);
    test.press("escape");
    assert!(!card(&mut test));
    test.is_on_question();
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn shortcuts_are_recorded(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 2, cx);
    test.press("ctrl-shift-p");
    test.write("toggle sidebar");
    test.press("ctrl-enter");
    test.is_on("shortcut");
    assert_eq!(
        test.titles(),
        ["Alt+/", "Add Shortcut…", "Reset to Default"]
    );
    // Escape leaves the recorder only.
    test.press("down enter escape");
    test.is_on("shortcut");
    // A letter alone cannot start a shortcut. Alt+T is taken: Enter asks once more.
    test.press("enter x alt-t enter");
    test.is_on("shortcut");
    assert_eq!(test.titles().len(), 3);
    test.press("backspace ctrl-b s enter");
    assert_eq!(test.titles()[0], "Ctrl+B S");
    let tabs = test
        .app
        .state()
        .session(&test.session)
        .unwrap()
        .windows
        .len();
    assert_eq!(tabs, 2);
    test.press("escape escape");
    test.types_in_the_terminal("recorded");
    let placement = |test: &mut Keyboard| {
        let get = |cx: &mut gpui::App| Settings::get(cx).toolbar_placement;
        test.app.cx.update(get)
    };
    let before = placement(&mut test);
    test.press("ctrl-b s");
    assert_ne!(placement(&mut test), before);

    test.app.run(0, "client.shortcuts.edit");
    test.write("toggle sidebar");
    test.press("enter backspace");
    assert_eq!(test.titles()[0], "Alt+/");
    test.press("backspace");
    assert_eq!(test.titles().len(), 2);
    test.press("down enter");
    assert_eq!(test.titles()[0], "Alt+/");
    test.press("escape escape");
    test.types_in_the_terminal("reset");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_question_goes_to_another_window_when_its_own_closes(cx: &mut TestAppContext) {
    let init = r#"rex.action{ name = "one", title = "One", run = function(ctx, args)
        local name = rex.ui.input({ title = "Name" })
        if name then rex.session.set_label{ label = name } end
    end } rex.bind("alt+1", "one")"#;
    let mut test = Keyboard::start(init, 1, cx);
    test.app.run(0, "client.window.new");
    test.app.rest();
    let first = test.app.windows[0];
    let windows = test.app.cx.windows();
    let second = windows
        .into_iter()
        .find(|window| window.window_id() != first.window_id());
    test.app.windows.push(second.unwrap());
    let _ = first.update(test.app.cx, |_, window, _| window.activate_window());
    test.app.rest();
    test.press("alt-1");
    test.is_on_question();
    let _ = first.update(test.app.cx, |_, window, _| window.remove_window());
    test.app.windows.remove(0);
    test.app.rest();
    test.is_on_question();
    test.app.rest_for(CALM);
    test.write("ada");
    test.press("enter");
    assert_eq!(test.label(), "ada");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_very_large_folder_is_listed_by_what_is_typed(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let folder = test.folder().join("large");
    std::fs::create_dir_all(&folder).unwrap();
    for index in 0..12_000 {
        std::fs::write(folder.join(format!("file-{index:05}")), "").unwrap();
    }
    test.press("ctrl-alt-i");
    test.write(&format!("{}/", folder.display()));
    // The server gives a part, and says that there is more.
    let shown = test.titles().len();
    assert!(shown > 100 && shown < 12_000, "{shown}");
    test.write("file-1199");
    let titles = test.titles();
    assert_eq!((titles.len(), titles[9].as_str()), (10, "file-11999"));
    test.press("escape");
    test.types_in_the_terminal("quick");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_palette_is_enough_for_actions_without_a_shortcut(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let run = |test: &mut Keyboard, name: &str, value: &str| {
        test.press("ctrl-shift-p");
        test.write(name);
        test.press("enter");
        if !value.is_empty() {
            let page = test.page().unwrap_or_else(|| panic!("{name} asks nothing"));
            assert!(page.id.starts_with("argument:"), "{name}: {}", page.id);
            test.write(value);
            test.press("enter");
        }
        let page = test.page().map(|page| (page.id, test.titles()));
        assert_eq!(page, None, "{name}");
    };
    test.press("alt-d");
    let before = test.layout();
    run(&mut test, "resize pane", "left");
    assert_ne!(test.layout(), before);
    run(&mut test, "balance splits", "");
    assert_eq!(test.layout(), before);

    run(&mut test, "copy block id", "");
    let copied = test
        .app
        .cx
        .read_from_clipboard()
        .and_then(|item| item.text());
    assert_eq!(copied, Some(test.panes().1.to_string()));

    test.write("seq 200");
    run(&mut test, "send key", "enter");
    let bottom = test.first_line();
    assert!(bottom > 100.);
    run(&mut test, "scroll by lines", "-50");
    assert_eq!(test.first_line(), bottom - 50.);
    run(&mut test, "scroll by pages", "20");
    assert_eq!(test.first_line(), bottom);

    run(&mut test, "close other panes", "");
    test.app.key(0, "enter");
    test.app.rest();
    assert_eq!(test.panes().0.len(), 1);
    test.types_in_the_terminal("alone");

    let first = test
        .app
        .workspace(0, |workspace, _, _| workspace.session_id().cloned());
    run(&mut test, "new session", "");
    let shown = |test: &mut Keyboard| {
        (test.app).workspace(0, |workspace, _, _| workspace.session_id().cloned())
    };
    assert_ne!(shown(&mut test), first);
    run(&mut test, "previous session", "");
    assert_eq!(shown(&mut test), first);
    run(&mut test, "next session", "");
    assert_ne!(shown(&mut test), first);
}

impl Keyboard<'_> {
    /// An input method shows what it composes in the focused field.
    fn compose(&mut self, field: &Entity<InputState>, text: &str) {
        let field = field.clone();
        self.app.workspace(0, |_, window, cx| {
            assert!(field.focus_handle(cx).is_focused(window));
            field.update(cx, |field, cx| {
                field.replace_and_mark_text_in_range(None, text, None, window, cx);
            });
        });
        self.app.rest();
        let shown = self.app.cx.read(|cx| field.read(cx).value());
        assert_eq!(shown, text);
    }

    /// What it writes goes where the window says, as the desktop does it.
    fn commit(&mut self, text: &str) {
        let written = gpui::Keystroke {
            key: text.to_owned(),
            key_char: Some(text.to_owned()),
            ..Default::default()
        };
        self.app.cx.dispatch_keystroke(self.app.windows[0], written);
        self.app.rest();
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn an_input_method_writes_in_the_field_that_has_the_focus(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let japan = test.rex.create_session(Some("\u{65e5}\u{672c}"), &cat());
    let japan = japan.wait().unwrap();
    test.app.rest();

    test.press("ctrl-shift-p");
    let field = test.app.workspace(0, |workspace, _, cx| {
        workspace.picker().unwrap().0.read(cx).input().clone()
    });
    test.compose(&field, "\u{306b}\u{307b}\u{3093}");
    test.commit("\u{65e5}\u{672c}");
    assert_eq!(
        test.app.cx.read(|cx| field.read(cx).value()),
        "\u{65e5}\u{672c}"
    );
    test.press("enter");
    let shown = test
        .app
        .workspace(0, |workspace, _, _| workspace.current_session());
    assert_eq!(shown, Some(japan));
    assert_eq!(test.text(), "", "the terminal got the text of the palette");

    test.press("ctrl-,");
    test.app.animate(0);
    test.commit("\u{65e5}\u{672c}");
    let searched = test.app.workspace(0, |workspace, _, cx| {
        workspace
            .settings()
            .map(|screen| screen.read(cx).searched(cx))
    });
    assert_eq!(searched.as_deref(), Some("\u{65e5}\u{672c}"));
}
