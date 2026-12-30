//! What programs say: marks, the activity, notifications and sounds. Nothing goes to the desktop
//! or to the speakers of the user.

use super::keys::Keyboard;
use super::*;
use crate::core::Badge;
use crate::hosts::HERE;
use crate::notify::{self, Click, Event, Notification, Order, Outputs, Topic};
use base64::prelude::*;
use dinorex_ui::settings::list::Page;
use dinorex_ui::{ActivityGrouping, Sound, ToolbarPlacement};
use futures::channel::mpsc::UnboundedSender;
use gpui::{VisualTestContext, px};
use serde_json::json;
use std::sync::mpsc::Receiver;

struct Outside {
    desktop: Receiver<Order>,
    sounds: Receiver<(Sound, f32)>,
    events: UnboundedSender<Event>,
}

impl Outside {
    fn start(test: &mut Keyboard) -> Self {
        let (orders, desktop) = std::sync::mpsc::channel();
        let (played, sounds) = std::sync::mpsc::channel();
        let (events, heard) = futures::channel::mpsc::unbounded();
        let outputs = Outputs {
            desktop: orders,
            sounds: played,
            events: heard,
        };
        test.app.cx.update(|cx| notify::start_with(outputs, cx));
        Self {
            desktop,
            sounds,
            events,
        }
    }

    fn orders(&self) -> Vec<Order> {
        self.desktop.try_iter().collect()
    }

    fn click(&self, topic: &Topic) {
        let click = Click {
            topic: topic.clone(),
            token: None,
        };
        self.events.unbounded_send(Event::Clicked(click)).unwrap();
    }
}

/// What a program writes to say that it is in a state.
pub fn status(state: &str, message: &str) -> String {
    let message = BASE64_STANDARD.encode(message);
    format!("\x1b]7501;state={state}:msg={message}\x1b\\")
}

impl Keyboard<'_> {
    /// The program of this tab writes that: `cat` gives back each line.
    fn program_writes(&mut self, tab: usize, text: &str) {
        let pane = self.pane_of(tab);
        self.writes_in(&pane, text);
    }

    fn writes_in(&mut self, pane: &BlockId, text: &str) {
        let text = json!({ "data": format!("{text}\n") });
        let written = self.rex.call_block(&self.session, pane, "write", text);
        written.wait().unwrap();
        self.app.rest();
    }

    fn pane_of(&mut self, tab: usize) -> BlockId {
        let state = self.app.state();
        let session = state.session(&self.session).unwrap();
        let tab = session.window(&self.tabs[tab]).unwrap();
        tab.blocks().next().unwrap().id.clone()
    }

    fn badge(&mut self, tab: usize) -> Option<Badge> {
        let pane = self.pane_of(tab);
        self.badge_of(&pane)
    }

    fn badge_of(&mut self, pane: &BlockId) -> Option<Badge> {
        self.app
            .core
            .read_with(self.app.cx, |core, _| core.badge(pane))
    }

    /// Lets a topic change again.
    fn a_second_later(&mut self) {
        self.app.cx.executor().advance_clock(Duration::from_secs(1));
        self.app.rest();
    }

    /// The groups of the activity, and how many panes each has.
    fn groups(&mut self) -> Vec<(String, usize)> {
        let groups = self.app.core.read_with(self.app.cx, |core, _| {
            core.activity(ActivityGrouping::Priority, false, "")
        });
        let count = |group: crate::core::Group| (group.title.to_string(), group.entries.len());
        groups.into_iter().map(count).collect()
    }

    fn goes_to_the_background(&mut self) {
        let window = self.app.windows[0];
        VisualTestContext::from_window(window, self.app.cx).deactivate_window();
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn statuses_are_listed_and_seen(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 4, cx);
    test.comes_to_the_front();
    test.program_writes(1, &status("working", "Reading"));
    test.program_writes(2, &status("done", "All good"));
    test.program_writes(3, &status("blocked", "Go on?"));
    let group = |name: &str| (name.to_owned(), 1);
    assert_eq!(
        test.groups(),
        [group("Blocked"), group("Working"), group("Done")]
    );
    assert_eq!(test.badge(1), None);
    assert_eq!(test.badge(3), Some(Badge::Blocked));

    // The first one after this tab, then the next one.
    test.app.run(0, "dinorex.activity.next");
    test.app.rest();
    assert_eq!(test.app.tab(0), Some(test.tabs[2].clone()));
    assert_eq!(test.badge(2), None);
    test.app.run(0, "dinorex.activity.next");
    test.app.rest();
    assert_eq!(test.app.tab(0), Some(test.tabs[3].clone()));
    // A question waits for an answer, not for a look.
    assert_eq!(test.badge(3), Some(Badge::Blocked));

    test.app.run(0, "dinorex.activity.clear");
    test.app.rest();
    assert_eq!(test.groups(), [group("Blocked"), group("Working")]);
    test.program_writes(3, &status("clear", ""));
    assert_eq!(test.groups(), [group("Working")]);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_popup_goes_to_the_pane(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 3, cx);
    test.comes_to_the_front();
    test.program_writes(1, &status("done", "All good"));
    test.program_writes(2, &status("error", "No disk left"));
    test.press("ctrl-.");
    let is_open = |test: &mut Keyboard| {
        test.app
            .workspace(0, |workspace, _, _| workspace.activity_popup().is_some())
    };
    assert!(is_open(&mut test));
    test.press("down enter");
    assert!(!is_open(&mut test));
    assert_eq!(test.app.tab(0), Some(test.tabs[1].clone()));

    test.press("ctrl-.");
    test.write("disk");
    test.press("enter");
    assert_eq!(test.app.tab(0), Some(test.tabs[2].clone()));
    test.press("ctrl-. escape");
    assert!(!is_open(&mut test));
    test.types_in_the_terminal("back");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_click_opens_its_row_even_when_another_one_is_selected(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 4, cx);
    test.comes_to_the_front();
    for tab in 1..4 {
        test.program_writes(tab, &status("done", "All good"));
    }
    test.press("ctrl-.");
    test.app.animate(0);
    let button = test.app.workspace(0, |workspace, _, _| {
        workspace.openers.activity.bounds().unwrap()
    });
    // On the first row, under its heading.
    let at = gpui::point(button.right() - px(150.), button.bottom() + px(60.));
    let window = test.app.windows[0];
    VisualTestContext::from_window(window, test.app.cx).simulate_mouse_move(
        at,
        None,
        gpui::Modifiers::default(),
    );
    let rows: Vec<_> = test.app.core.read_with(test.app.cx, |core, _| {
        let groups = core.activity(ActivityGrouping::Priority, false, "");
        let entries = groups.into_iter().flat_map(|group| group.entries);
        entries.map(|entry| entry.tab).collect()
    });
    test.press("down");
    test.click(at);
    assert_eq!(test.app.tab(0).as_ref(), Some(&rows[0]));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_tab_marked_as_unread_stays_so_until_the_next_visit(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 2, cx);
    test.comes_to_the_front();
    test.app.run(0, "client.tab.unread");
    test.app.rest();
    assert_eq!(test.badge(0), Some(Badge::Unread));
    test.app.run(0, "client.tab.next");
    test.app.rest();
    assert_eq!(test.badge(0), Some(Badge::Unread));
    test.app.run(0, "client.tab.previous");
    test.app.rest();
    assert_eq!(test.badge(0), None);

    // A bell on a tab that nobody looks at.
    let _outside = Outside::start(&mut test);
    test.program_writes(1, "\x07");
    assert_eq!(test.badge(1), Some(Badge::Unread));
    test.app.run(0, "client.tab.next");
    test.app.run(0, "client.tab.mute");
    test.app.run(0, "client.tab.previous");
    test.app.rest();
    test.program_writes(1, "\x07");
    assert_eq!(test.badge(1), None);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn news_are_in_the_window_or_on_the_desktop(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 3, cx);
    test.comes_to_the_front();
    let outside = Outside::start(&mut test);
    // The tab on screen says it by itself.
    test.program_writes(0, &status("done", "Seen"));
    assert_eq!(test.app.notice(0), None);
    test.program_writes(1, "\x1b]777;notify;Build;<b>ok</b>\x1b\\");
    assert_eq!(test.app.notice(0).as_deref(), Some("Build"));
    assert_eq!(outside.orders(), []);
    // It is read with its tab.
    test.app.run(0, "client.tab.next");
    test.app.rest();
    assert_eq!(test.app.notice(0), None);

    test.goes_to_the_background();
    let pane = test.pane_of(2);
    test.program_writes(2, &status("blocked", "Go on?"));
    let topic = Topic::Status(crate::hosts::HERE, pane);
    let orders = outside.orders();
    let [
        Order::Show(Notification {
            topic: shown, body, ..
        }),
    ] = &orders[..]
    else {
        panic!("one notification: {orders:?}");
    };
    assert_eq!(shown, &topic);
    // Where it comes from is first: the desktop cuts the end.
    assert!(body.contains(" · ") && body.ends_with("\nGo on?"), "{body}");

    outside.click(&topic);
    test.app.rest();
    assert_eq!(test.app.tab(0), Some(test.tabs[2].clone()));
    assert_eq!(outside.orders(), [Order::Close(topic.clone())]);

    // The answer takes the notification away.
    test.goes_to_the_background();
    test.a_second_later();
    test.program_writes(2, &status("working", ""));
    test.program_writes(2, &status("blocked", "Again?"));
    test.program_writes(2, &status("working", ""));
    let orders = outside.orders();
    assert_eq!(orders.len(), 2, "{orders:?}");
    assert_eq!(orders[1], Order::Close(topic));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn many_news_make_one_notification(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 7, cx);
    let outside = Outside::start(&mut test);
    test.goes_to_the_background();
    for tab in 1..7 {
        test.program_writes(tab, &status("done", ""));
    }
    test.a_second_later();
    let orders = outside.orders();
    let shown = orders.iter().filter_map(|order| match order {
        Order::Show(shown) => Some(shown),
        Order::Close(_) => None,
    });
    let (crowd, others): (Vec<_>, Vec<_>) = shown.partition(|shown| shown.topic == Topic::Crowd);
    assert_eq!(others.len(), 3);
    let last = crowd.last().expect("a group");
    assert_eq!(last.title, "3 more programs have news");

    // Once it has gone, the next one starts to count again.
    let gone = Event::Gone(Topic::Crowd, last.turn);
    outside.events.unbounded_send(gone).unwrap();
    test.a_second_later();
    test.program_writes(6, &status("working", ""));
    test.program_writes(6, &status("done", ""));
    let orders = outside.orders();
    let [Order::Show(again)] = &orders[..] else {
        panic!("one notification: {orders:?}");
    };
    assert_eq!(again.title, "1 more program has news");
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_program_in_a_loop_shows_its_last_words_once_per_second(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 2, cx);
    let outside = Outside::start(&mut test);
    test.goes_to_the_background();
    let loop_of = |name: &str| -> String {
        let notify = |turn| format!("\x1b]777;notify;Loop;{name} {turn}\x1b\\");
        (0..100).map(notify).collect()
    };
    let bodies = |outside: &Outside| -> Vec<String> {
        let orders = outside.orders().into_iter();
        let bodies = orders.map(|order| match order {
            Order::Show(shown) => shown.body.lines().last().unwrap().to_owned(),
            Order::Close(topic) => panic!("{topic:?} is closed"),
        });
        bodies.collect()
    };
    test.program_writes(1, &loop_of("first"));
    assert_eq!(bodies(&outside), ["first 0"]);
    test.a_second_later();
    assert_eq!(bodies(&outside), ["first 99"]);
    test.program_writes(1, &loop_of("second"));
    assert!(bodies(&outside).is_empty());
    test.a_second_later();
    assert_eq!(bodies(&outside), ["second 99"]);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_name_of_a_tab_cannot_hide_where_a_notification_comes_from(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 2, cx);
    let outside = Outside::start(&mut test);
    test.goes_to_the_background();
    let long = "x".repeat(300);
    test.program_writes(1, &format!("\x1b]2;a\u{202e}b{long}\x1b\\"));
    test.program_writes(1, "\x1b]777;notify;Title;Words\x1b\\");
    let orders = outside.orders();
    let [Order::Show(shown)] = &orders[..] else {
        panic!("one notification: {orders:?}");
    };
    let origin = shown.body.lines().next().unwrap();
    assert!(origin.starts_with("abxxx"), "{origin}");
    assert!(origin.contains("… · "), "{origin}");
}

/// Splits the first tab, and puts its first pane behind the new one, which is zoomed.
fn hide_first_pane(test: &mut Keyboard) -> BlockId {
    let hidden = test.pane_of(0);
    let split = NewSplit {
        anchor: Anchor::Block(hidden.clone()),
        direction: Direction::Horizontal,
        side: Side::After,
        ratio: 0.5,
        block: cat(),
        focus: true,
    };
    test.rex.split(&test.session, &split).unwrap();
    test.app.rest();
    test.app.run(0, "pane.zoom");
    test.app.rest();
    assert!(test.is_zoomed());
    hidden
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_pane_behind_another_one_is_not_seen(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    test.comes_to_the_front();
    let _outside = Outside::start(&mut test);
    let hidden = hide_first_pane(&mut test);
    test.writes_in(&hidden, &status("done", "All good"));
    assert!(test.app.notice(0).is_some());
    assert_eq!(test.badge_of(&hidden), Some(Badge::Done));
    test.app.run(0, "pane.zoom");
    test.app.rest();
    assert_eq!(test.app.notice(0), None);
    assert_eq!(test.badge_of(&hidden), None);

    // The mark of a bell waits for its pane too.
    test.app.run(0, "pane.zoom");
    test.app.rest();
    test.writes_in(&hidden, "\x07");
    assert_eq!(test.badge_of(&hidden), Some(Badge::Unread));
    test.app.run(0, "pane.zoom");
    test.app.rest();
    assert_eq!(test.badge_of(&hidden), None);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_click_shows_a_pane_that_was_hidden_in_its_tab(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    test.comes_to_the_front();
    let outside = Outside::start(&mut test);
    let hidden = hide_first_pane(&mut test);
    let sees = |test: &mut Keyboard| {
        let (session, pane) = (test.session.clone(), hidden.clone());
        test.app.workspace(0, move |workspace, _, cx| {
            workspace.is_watched(&session, &pane, cx)
        })
    };
    // Behind a zoomed pane, then in a capsule.
    let float: &[&str] = &["pane.float", "pane.minimize_floating"];
    for hides in [&[], float] {
        for action in hides {
            test.app.run(0, action);
            test.app.rest();
        }
        assert!(!sees(&mut test));
        test.writes_in(&hidden, &status("blocked", "Go on?"));
        outside.click(&Topic::Status(HERE, hidden.clone()));
        test.app.rest();
        assert!(sees(&mut test), "after {hides:?}");
        test.writes_in(&hidden, &status("working", ""));
        test.a_second_later();
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_pane_under_the_settings_is_not_seen(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    test.comes_to_the_front();
    let _outside = Outside::start(&mut test);
    test.app.run(0, "client.settings");
    test.app.rest();
    test.program_writes(0, &status("done", "All good"));
    assert!(test.app.notice(0).is_some());
    assert_eq!(test.badge(0), Some(Badge::Done));
    test.app.workspace(0, |workspace, window, cx| {
        workspace.close_settings(window, cx)
    });
    test.app.rest();
    assert_eq!(test.app.notice(0), None);
    assert_eq!(test.badge(0), None);
}

/// The window in front, by the order they were opened in.
fn front(test: &mut Keyboard) -> Option<usize> {
    let front = test.app.cx.update(|cx| cx.active_window())?;
    let mut windows = test.app.cx.windows().into_iter();
    windows.position(|window| window == front)
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_click_opens_the_window_of_the_tab(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 3, cx);
    test.comes_to_the_front();
    let outside = Outside::start(&mut test);
    let (session, own) = (test.session.clone(), test.tabs[1].clone());
    test.app
        .cx
        .update(|cx| windows::open_for(&HERE, &session, &own, cx));
    test.app.rest();
    test.app.windows = test.app.cx.windows();
    let click = |test: &mut Keyboard, tab: usize| {
        // The window of one tab is the last one used, and the app is behind.
        let alone = test.app.windows[1];
        let _ = alone.update(test.app.cx, |_, window, _| window.activate_window());
        test.app.rest();
        VisualTestContext::from_window(alone, test.app.cx).deactivate_window();
        test.program_writes(tab, &status("blocked", "Go on?"));
        let topic = Topic::Status(HERE, test.pane_of(tab));
        outside.click(&topic);
        test.app.rest();
        front(test)
    };
    assert_eq!(click(&mut test, 2), Some(0));
    assert_eq!(test.app.tab(0), Some(test.tabs[2].clone()));
    assert_eq!(click(&mut test, 1), Some(1));
    assert_eq!(test.app.tab(0), Some(test.tabs[2].clone()));

    // Without a window for the others, one opens.
    let with_tabs = test.app.windows[0];
    let _ = with_tabs.update(test.app.cx, |_, window, _| window.remove_window());
    test.app.rest();
    test.app.windows = vec![with_tabs, test.app.cx.windows()[0]];
    let new = click(&mut test, 0).unwrap();
    test.app.windows = test.app.cx.windows();
    assert_eq!(test.app.windows.len(), 2);
    assert_eq!(test.app.tab(new), Some(test.tabs[0].clone()));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn sounds_follow_the_settings(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 2, cx);
    test.comes_to_the_front();
    let outside = Outside::start(&mut test);
    let played = |outside: &Outside| outside.sounds.try_iter().count();
    test.program_writes(1, &status("blocked", "Go on?"));
    assert_eq!(played(&outside), 1);
    // The user hears the volume that they choose.
    test.app
        .change_settings(|settings| settings.sound_volume = 0.2);
    test.app.rest();
    let heard: Vec<_> = outside.sounds.try_iter().collect();
    assert_eq!(heard.len(), 1);
    assert_eq!(heard[0].1, 0.2);

    test.app.change_settings(|settings| settings.sounds = false);
    test.app.rest_for(Duration::from_millis(800));
    test.program_writes(1, &status("clear", ""));
    test.program_writes(1, &status("blocked", "Again?"));
    assert_eq!(played(&outside), 0);
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_session_opens_on_the_tab_that_waits(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 3, cx);
    let created = test.rex.create_session(Some("other"), &cat());
    let other = created.wait().unwrap();
    test.app.rest();
    let show = |test: &mut Keyboard, session: &SessionId| {
        test.app
            .workspace(0, |workspace, _, cx| workspace.show_session(session, cx));
        test.app.rest();
    };
    show(&mut test, &other);
    test.program_writes(2, &status("blocked", "Go on?"));
    let session = test.session.clone();
    show(&mut test, &session);
    assert_eq!(test.app.tab(0), Some(test.tabs[2].clone()));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn the_card_of_a_tab_waits_then_goes_to_its_pane(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 2, cx);
    test.app
        .change_settings(|settings| settings.toolbar_placement = ToolbarPlacement::Left);
    test.program_writes(1, &status("working", "Reading"));
    let about = crate::workspace::Named::Tab(test.session.clone(), test.tabs[1].clone());
    let hover = about.clone();
    test.app
        .workspace(0, |workspace, _, cx| workspace.hover_about(hover, cx));
    let shown = |test: &mut Keyboard| {
        test.app
            .workspace(0, |workspace, _, _| workspace.shown_card())
    };
    test.app.cx.run_until_parked();
    assert_eq!(shown(&mut test), None);
    test.app
        .cx
        .executor()
        .advance_clock(Duration::from_millis(600));
    test.app.cx.run_until_parked();
    assert_eq!(shown(&mut test), Some(about.clone()));
    // Not over a list.
    test.app.run(0, "client.palette.toggle");
    test.app.rest();
    assert_eq!(shown(&mut test), None);
    test.app.run(0, "client.palette.toggle");
    test.app.rest();
    // The pointer jumps from the tab to the card, then goes away.
    for (held, expected) in [(true, Some(about)), (false, None)] {
        test.app.workspace(0, |workspace, _, cx| {
            workspace.hold_card(held, cx);
            workspace.leave_card(cx);
        });
        let executor = test.app.cx.executor();
        executor.advance_clock(Duration::from_millis(600));
        test.app.cx.run_until_parked();
        assert_eq!(shown(&mut test), expected);
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn tailscale_tells_when_it_needs_the_user(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    test.comes_to_the_front();
    let outside = Outside::start(&mut test);
    let says = |test: &mut Keyboard, state: &str, error: Option<&str>| {
        test.a_second_later();
        let cx = &mut test.app.cx;
        cx.update(|cx| notify::tailscale::says(state, error, cx));
        test.app.rest();
    };
    // The server of the test has said that it is off.
    let end = std::time::Instant::now() + PATIENCE;
    while !test.app.cx.update(|cx| notify::tailscale::is_known(cx)) {
        assert!(std::time::Instant::now() < end);
        test.app.settle();
    }
    says(&mut test, "running", None);
    assert_eq!(test.app.notice(0), None);
    says(&mut test, "needs_login", None);
    let notice = test.app.notice(0);
    assert_eq!(notice.as_deref(), Some("Tailscale Needs You to Sign In"));
    says(&mut test, "running", None);
    assert_eq!(test.app.notice(0), None);

    test.app
        .change_settings(|settings| settings.tells_tailscale_failures = false);
    says(&mut test, "starting", Some("no network"));
    assert_eq!(test.app.notice(0), None);

    // Without a window in front, the desktop shows it, and a click opens the page.
    test.goes_to_the_background();
    says(&mut test, "needs_machine_approval", None);
    let orders = outside.orders();
    assert!(
        matches!(&orders[..], [Order::Show(shown)] if shown.topic == Topic::Tailscale),
        "{orders:?}"
    );
    outside.click(&Topic::Tailscale);
    test.app.rest();
    let page = test.app.workspace(0, |workspace, _, cx| {
        workspace
            .settings()
            .map(|settings| settings.read(cx).page())
    });
    assert_eq!(page, Some(Page::Server));
}
