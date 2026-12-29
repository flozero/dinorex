use super::*;
use crate::{CALM, init};
use gpui::{
    Focusable, InputEvent as _, KeyDownEvent, Keystroke, MouseButton, MouseMoveEvent,
    TestAppContext, VisualTestContext, actions, div, point, size,
};

actions!(control_tests, [Shortcut]);

/// A window with a picker over a button as large as the window.
struct Host {
    picker: Entity<Picker>,
    events: Vec<PickerEvent>,
    clicks: usize,
    shortcuts: usize,
    _events: Subscription,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let behind = div().id("behind").size_full().on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, _| this.clicks += 1),
        );
        div()
            .size_full()
            .on_action(cx.listener(|this, _: &Shortcut, _, _| this.shortcuts += 1))
            .child(behind)
            .child(self.picker.clone())
    }
}

struct Test<'a> {
    host: Entity<Host>,
    picker: Entity<Picker>,
    cx: &'a mut VisualTestContext,
}

fn open(page: Page, cx: &mut TestAppContext) -> Test<'_> {
    cx.update(|cx| init(Settings::default(), cx));
    let (host, cx) = cx.add_window_view(|window, cx| {
        let picker = cx.new(|cx| Picker::new(Kind::Palette, page, window, cx));
        let events = cx.subscribe(&picker, |this: &mut Host, _, event, _| {
            this.events.push(event.clone());
        });
        Host {
            picker,
            events: Vec::new(),
            clicks: 0,
            shortcuts: 0,
            _events: events,
        }
    });
    cx.simulate_resize(size(px(800.), px(600.)));
    let picker = host.read_with(cx, |host, _| host.picker.clone());
    Test { host, picker, cx }
}

impl Test<'_> {
    /// Presses and releases each key.
    fn press(&mut self, keys: &'static str) {
        for key in keys.split(' ') {
            self.cx.simulate_keystrokes(key);
        }
    }

    /// The key is down since before, and repeats.
    fn repeat(&mut self, key: &'static str) {
        let keystroke = Keystroke::parse(key).expect("known keys");
        self.cx.simulate_event(KeyDownEvent {
            keystroke,
            is_held: true,
            prefer_character_input: false,
        });
    }

    fn selected(&mut self) -> String {
        let picker = &self.picker;
        let selected = picker.read_with(self.cx, |picker, _| picker.selected_id());
        selected.unwrap_or_default().to_string()
    }

    fn events(&mut self) -> Vec<PickerEvent> {
        let host = &self.host;
        host.update(self.cx, |host, _| std::mem::take(&mut host.events))
    }

    fn open(&mut self, page: Page) {
        self.picker.update_in(self.cx, |picker, window, cx| {
            picker.open(page, window, cx);
        });
        self.cx.run_until_parked();
    }

    fn text(&mut self) -> String {
        let picker = &self.picker;
        picker.read_with(self.cx, |picker, cx| {
            picker.field.read(cx).value().to_string()
        })
    }
}

fn sections(names: &[&'static str]) -> Vec<Section> {
    let items = names.iter().map(|name| Item::new(*name, *name));
    vec![Section::new(items.collect())]
}

fn page(id: &'static str, names: &[&'static str]) -> Page {
    Page::new(id, "Search…", sections(names))
}

const NAMES: [&str; 4] = ["alpha", "beta", "gamma", "delta"];

/// The middle of a row of the palette, in a window 800 wide.
fn row(index: usize) -> Point<Pixels> {
    point(px(400.), px(76. + 45. + 14. + 28. * index as f32))
}

fn chosen(page: &'static str, item: &'static str) -> PickerEvent {
    PickerEvent::Chosen {
        page: page.into(),
        item: item.into(),
    }
}

fn cancelled(page: &'static str) -> PickerEvent {
    PickerEvent::Cancelled { page: page.into() }
}

#[gpui::test]
fn keys_move_and_choose(cx: &mut TestAppContext) {
    let mut test = open(page("root", &NAMES), cx);
    assert_eq!(test.selected(), "alpha");
    for (keys, selected) in [
        ("down", "beta"),
        ("ctrl-n ctrl-j", "delta"),
        ("ctrl-p ctrl-k", "beta"),
        ("end", "delta"),
        ("home", "alpha"),
        ("tab tab shift-tab", "beta"),
        ("pagedown", "delta"),
        ("pageup up", "alpha"),
    ] {
        test.press(keys);
        assert_eq!(test.selected(), selected, "after {keys}");
    }
    test.press("down enter");
    assert_eq!(test.events(), [chosen("root", "beta")]);
}

#[gpui::test]
fn shortcuts_of_the_app_wait_while_the_list_is_open(cx: &mut TestAppContext) {
    let mut test = open(page("root", &NAMES), cx);
    let bind = |keys| gpui::KeyBinding::new(keys, Shortcut, None);
    test.cx
        .update(|_, cx| cx.bind_keys([bind("ctrl-j"), bind("ctrl-t")]));
    test.press("ctrl-j");
    assert_eq!(test.selected(), "beta");
    test.press("ctrl-t");
    let host = &test.host;
    assert_eq!(host.read_with(test.cx, |host, _| host.shortcuts), 1);
}

#[gpui::test]
fn back_returns_to_the_same_row(cx: &mut TestAppContext) {
    let mut test = open(page("root", &NAMES), cx);
    test.cx.simulate_input("a");
    test.press("down down");
    let before = test.selected();
    for back in ["escape", "backspace"] {
        test.events();
        test.open(page("sub", &["one", "two"]));
        assert_eq!((test.selected(), test.text()), ("one".into(), "".into()));
        test.press("down");
        test.press(back);
        assert_eq!((test.selected(), test.text()), (before.clone(), "a".into()));
        assert_eq!(test.events(), [cancelled("sub")], "{back}");
    }
    test.press("escape");
    let dismissed = PickerEvent::Dismissed { by_click: false };
    assert_eq!(test.events(), [cancelled("root"), dismissed]);
}

#[gpui::test]
fn a_key_kept_down_acts_once(cx: &mut TestAppContext) {
    let mut test = open(page("root", &NAMES), cx);
    // Down since before the picker.
    test.repeat("enter");
    test.repeat("escape");
    assert_eq!(test.events(), []);
    test.press("enter");
    test.repeat("enter");
    assert_eq!(test.events(), [chosen("root", "alpha")]);
    test.open(page("sub", &NAMES));
    test.cx.simulate_input("x");
    test.events();
    test.press("backspace");
    test.repeat("backspace");
    assert_eq!(test.text(), "");
    assert!(!test.events().contains(&cancelled("sub")));
    test.press("backspace");
    test.press("backspace");
    assert!(test.events().contains(&cancelled("sub")));
}

#[gpui::test]
fn enter_waits_on_a_page_that_opens_by_itself(cx: &mut TestAppContext) {
    let mut root = page("root", &NAMES);
    root.unasked = true;
    let mut test = open(root, cx);
    test.press("a enter ctrl-enter");
    assert!(!test.events().contains(&chosen("root", "alpha")));
    std::thread::sleep(CALM + std::time::Duration::from_millis(20));
    // From now on, the user types for this page.
    test.press("l");
    test.events();
    test.press("enter");
    assert_eq!(test.events(), [chosen("root", "alpha")]);
}

#[gpui::test]
fn every_key_waits_on_a_guarded_page(cx: &mut TestAppContext) {
    let mut root = page("root", &NAMES);
    (root.unasked, root.guarded) = (true, true);
    let mut test = open(root, cx);
    test.press("a enter ctrl-enter escape");
    test.cx.simulate_input("typed for a terminal");
    assert_eq!(test.events(), []);
    assert_eq!(test.text(), "");
    std::thread::sleep(CALM + std::time::Duration::from_millis(20));
    // From now on, the user types for this page.
    test.press("l");
    test.events();
    test.press("enter");
    assert_eq!(test.events(), [chosen("root", "alpha")]);
}

#[gpui::test]
fn the_selection_is_previewed(cx: &mut TestAppContext) {
    let mut themes = page("theme", &NAMES);
    themes.previews = true;
    let mut test = open(page("root", &NAMES), cx);
    test.open(themes);
    assert!(test.events().is_empty());
    test.press("down");
    let previewed = |item: &'static str| PickerEvent::Previewed {
        page: "theme".into(),
        item: item.into(),
    };
    assert_eq!(test.events(), [previewed("beta")]);
    test.cx.simulate_input("del");
    assert!(test.events().contains(&previewed("delta")));
    test.press("escape");
    assert_eq!(test.events(), [cancelled("theme")]);
}

#[gpui::test]
fn several_items_are_ticked_then_confirmed(cx: &mut TestAppContext) {
    let confirm = "Add".into();
    let mut test = open(page("add", &NAMES).mode(Mode::Several { confirm }), cx);
    test.press("enter down down enter");
    assert!(test.events().is_empty());
    test.press("ctrl-enter");
    let items = vec!["alpha".into(), "gamma".into()];
    let page = "add".into();
    assert_eq!(test.events(), [PickerEvent::Confirmed { page, items }]);
}

#[gpui::test]
fn typed_text_can_be_the_answer(cx: &mut TestAppContext) {
    let confirm = "Rename to".into();
    let mut rename = page("rename", &[]).mode(Mode::Text { confirm });
    rename.text = "old".into();
    let mut test = open(rename, cx);
    test.cx.simulate_input("new");
    assert_eq!(test.text(), "new", "the old text is replaced");
    test.events();
    test.picker.update(test.cx, |picker, cx| {
        picker.set_invalid("rename", Some("Taken".into()), cx);
    });
    test.press("enter");
    assert!(test.events().is_empty());
    test.cx.simulate_input("er");
    test.events();
    test.press("enter");
    let entered = PickerEvent::Entered {
        page: "rename".into(),
        text: "newer".into(),
    };
    assert_eq!(test.events(), [entered]);
}

#[gpui::test]
fn a_disabled_item_tells_why(cx: &mut TestAppContext) {
    let mut root = page("root", &["alpha"]).action("bind", "Change Shortcut", "ctrl-enter");
    root.sections[0].items[0].disabled = Some("Nothing is open.".into());
    let mut test = open(root, cx);
    test.press("enter");
    let refused = PickerEvent::Refused {
        page: "root".into(),
        item: "alpha".into(),
        reason: "Nothing is open.".into(),
    };
    assert_eq!(test.events(), [refused]);
    test.press("ctrl-enter");
    let acted = PickerEvent::Acted {
        page: "root".into(),
        item: "alpha".into(),
        action: "bind".into(),
    };
    assert_eq!(test.events(), [acted]);
}

#[gpui::test]
fn backspace_edits_the_text_before_it_acts(cx: &mut TestAppContext) {
    let root = page("root", &NAMES).action("remove", "Remove", "backspace");
    let mut test = open(root, cx);
    test.cx.simulate_input("al");
    test.events();
    let removed = PickerEvent::Acted {
        page: "root".into(),
        item: "alpha".into(),
        action: "remove".into(),
    };
    test.press("backspace backspace");
    assert_eq!(test.text(), "");
    // Kept down, it stops at the end of the text.
    test.repeat("backspace");
    assert!(!test.events().contains(&removed));
    test.press("backspace");
    assert_eq!(test.events(), [removed]);
}

#[gpui::test]
fn numbers_choose_and_tab_completes(cx: &mut TestAppContext) {
    let mut root = page("root", &NAMES);
    root.numbered = true;
    root.sections[0].items[0].completion = Some("alpha/one".into());
    let mut test = open(root, cx);
    test.press("ctrl-3");
    assert_eq!(test.events(), [chosen("root", "gamma")]);
    test.press("a l");
    let rest = |test: &mut Test| {
        let picker = &test.picker;
        picker.read_with(test.cx, |picker, _| picker.completed_by())
    };
    assert_eq!(rest(&mut test).as_deref(), Some("pha/one"));
    test.press("tab");
    let typed = test
        .picker
        .read_with(test.cx, |picker, _| picker.text().clone());
    assert_eq!(typed, "alpha/one");
}

#[gpui::test]
fn a_disabled_item_completes_nothing(cx: &mut TestAppContext) {
    let mut root = page("root", &NAMES);
    let item = &mut root.sections[0].items[0];
    item.completion = Some("alpha/one".into());
    item.disabled = Some("Not this one.".into());
    let mut test = open(root, cx);
    test.press("tab");
    assert_eq!((test.text(), test.selected()), ("".into(), "beta".into()));
}

#[gpui::test]
fn a_page_is_changed_and_removed_under_another_one(cx: &mut TestAppContext) {
    let mut test = open(page("root", &NAMES), cx);
    let (picker, cx) = (test.picker.clone(), &mut *test.cx);
    picker.update_in(cx, |picker, window, cx| {
        picker.open(page("first", &["one"]), window, cx);
        picker.open(page("second", &["two"]), window, cx);
        picker.update_page(page("root", &["new"]), window, cx);
        picker.remove_page("first", window, cx);
    });
    assert_eq!(test.selected(), "two");
    test.press("escape");
    assert_eq!(test.selected(), "new");
}

#[gpui::test]
fn composed_text_keeps_its_keys(cx: &mut TestAppContext) {
    let mut test = open(page("root", &NAMES), cx);
    let field = test
        .picker
        .read_with(test.cx, |picker, _| picker.field.clone());
    field.update_in(test.cx, |field, window, cx| {
        field.replace_and_mark_text_in_range(None, "a", None, window, cx);
    });
    test.press("down enter");
    assert_eq!(test.selected(), "alpha");
    assert!(!test.events().contains(&chosen("root", "alpha")));
}

#[gpui::test]
fn the_pointer_selects_only_when_it_moves(cx: &mut TestAppContext) {
    let mut test = open(page("root", &NAMES), cx);
    let none = Modifiers::none();
    test.cx.simulate_mouse_move(row(2), None, none);
    assert_eq!(test.selected(), "gamma");
    test.press("home");
    test.cx.simulate_mouse_move(row(2), None, none);
    assert_eq!(test.selected(), "alpha");
    test.cx.simulate_mouse_move(row(1), None, none);
    assert_eq!(test.selected(), "beta");
    test.cx.simulate_click(row(1), none);
    assert_eq!(test.events(), [chosen("root", "beta")]);
}

/// The mouse acts on the last frame, even when the items have changed since.
#[gpui::test]
fn the_pointer_acts_on_what_is_shown(cx: &mut TestAppContext) {
    let mut test = open(page("root", &NAMES), cx);
    let none = Modifiers::none();
    test.cx.simulate_mouse_move(row(0), None, none);
    let picker = test.picker.clone();
    let mut change_then_send = |names: &[&'static str], event: MouseMoveEvent| {
        let sections = sections(names);
        test.cx.update(|window, cx| {
            picker.update(cx, |picker, cx| picker.set_sections("root", sections, cx));
            window.dispatch_event(event.to_platform_input(), cx);
        });
        test.cx.run_until_parked();
    };
    let to = |index| MouseMoveEvent {
        position: row(index),
        ..Default::default()
    };
    // Delta has gone.
    change_then_send(&["alpha"], to(3));
    // Gamma is not at its place any more.
    change_then_send(&NAMES, to(0));
    change_then_send(&["gamma", "alpha", "beta"], to(2));
    assert_eq!(test.selected(), "gamma");
    test.events();

    let (down, up) = press_at(row(0));
    test.cx.simulate_event(down);
    let picker = test.picker.clone();
    test.cx.update(|window, cx| {
        let other = sections(&["delta", "gamma"]);
        picker.update(cx, |picker, cx| picker.set_sections("root", other, cx));
        window.dispatch_event(up.to_platform_input(), cx);
    });
    assert_eq!(test.events(), [chosen("root", "gamma")]);
    // Another item is there at the release: it is not a click on it.
    let (down, up) = press_at(row(0));
    test.cx.simulate_event(down);
    test.picker.update(test.cx, |picker, cx| {
        picker.set_sections("root", sections(&["alpha", "delta"]), cx)
    });
    test.cx.simulate_event(up);
    assert_eq!(test.events(), []);
}

fn press_at(position: Point<Pixels>) -> (gpui::MouseDownEvent, gpui::MouseUpEvent) {
    let down = gpui::MouseDownEvent {
        position,
        click_count: 1,
        ..Default::default()
    };
    let up = gpui::MouseUpEvent {
        position,
        click_count: 1,
        ..Default::default()
    };
    (down, up)
}

#[gpui::test]
fn a_click_outside_closes_and_goes_through(cx: &mut TestAppContext) {
    let mut test = open(page("root", &NAMES), cx);
    let none = Modifiers::none();
    test.cx.simulate_click(row(0), none);
    test.events();
    let clicks = |test: &mut Test| test.host.read_with(test.cx, |host, _| host.clicks);
    assert_eq!(clicks(&mut test), 0);
    test.cx.simulate_click(point(px(20.), px(300.)), none);
    assert_eq!(clicks(&mut test), 1);
    let dismissed = PickerEvent::Dismissed { by_click: true };
    assert_eq!(test.events(), [cancelled("root"), dismissed]);
}

#[gpui::test]
fn another_active_window_does_not_close_the_list(cx: &mut TestAppContext) {
    let mut test = open(page("root", &NAMES), cx);
    test.cx.deactivate_window();
    assert!(test.events().is_empty());
    let picker = test.picker.clone();
    let focused = test
        .cx
        .update(|window, cx| picker.focus_handle(cx).is_focused(window));
    assert!(focused);
}

#[gpui::test]
fn only_the_visible_rows_of_a_long_list_are_drawn(cx: &mut TestAppContext) {
    let items = (0..10_000).map(|index| Item::new(format!("{index}"), format!("Row {index}")));
    let root = Page::new("root", "Search…", vec![Section::new(items.collect())]);
    let mut test = open(root, cx);
    test.press("end");
    assert_eq!(test.selected(), "9999");
    let drawn = test.picker.read_with(test.cx, |picker, _| {
        let state = picker.current();
        let scroll = -state.scroll.offset().y;
        state.list.visible(scroll, picker.viewport)
    });
    assert_eq!(drawn.end, 10_000);
    assert!(drawn.len() < 20, "{drawn:?}");
}
