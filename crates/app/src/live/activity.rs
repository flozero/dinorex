//! What programs say: marks, the activity, notifications and sounds. Nothing goes to the desktop
//! or to the speakers of the user.

use super::keys::Keyboard;
use super::*;
use crate::core::Badge;
use crate::notify::{self, Click, Order, Outputs, Topic};
use base64::prelude::*;
use dinorex_ui::{ActivityGrouping, Sound, ToolbarPlacement};
use futures::channel::mpsc::UnboundedSender;
use gpui::{VisualTestContext, px};
use serde_json::json;
use std::sync::mpsc::Receiver;

struct Outside {
    desktop: Receiver<Order>,
    sounds: Receiver<(Sound, f32)>,
    clicks: UnboundedSender<Click>,
}

impl Outside {
    fn start(test: &mut Keyboard) -> Self {
        let (orders, desktop) = std::sync::mpsc::channel();
        let (played, sounds) = std::sync::mpsc::channel();
        let (clicks, clicked) = futures::channel::mpsc::unbounded();
        let outputs = Outputs {
            desktop: orders,
            sounds: played,
            clicks: clicked,
        };
        let core = test.app.core.clone();
        test.app
            .cx
            .update(|cx| notify::start_with(&core, outputs, cx));
        Self {
            desktop,
            sounds,
            clicks,
        }
    }

    fn orders(&self) -> Vec<Order> {
        self.desktop.try_iter().collect()
    }
}

/// What a program writes to say that it is in a state.
fn status(state: &str, message: &str) -> String {
    let message = BASE64_STANDARD.encode(message);
    format!("\x1b]7501;state={state}:msg={message}\x1b\\")
}

impl Keyboard<'_> {
    /// The program of this tab writes that: `cat` gives back each line.
    fn program_writes(&mut self, tab: usize, text: &str) {
        let session = self.session.clone();
        let pane = self.pane_of(tab);
        let text = json!({ "data": format!("{text}\n") });
        let written = self.rex.call_block(&session, &pane, "write", text);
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
        self.app
            .core
            .read_with(self.app.cx, |core, _| core.badge(&pane))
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
    let topic = Topic::Status(pane);
    let orders = outside.orders();
    let [
        Order::Show {
            topic: shown, body, ..
        },
    ] = &orders[..]
    else {
        panic!("one notification: {orders:?}");
    };
    assert_eq!(shown, &topic);
    assert!(body.starts_with("Go on?\n"), "{body}");

    let click = Click {
        topic: topic.clone(),
        token: None,
    };
    outside.clicks.unbounded_send(click).unwrap();
    test.app.rest();
    assert_eq!(test.app.tab(0), Some(test.tabs[2].clone()));
    assert_eq!(outside.orders(), [Order::Close(topic.clone())]);

    // The answer takes the notification away.
    test.goes_to_the_background();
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
    let crowd = |order: &Order| {
        matches!(
            order,
            Order::Show {
                topic: Topic::Crowd,
                ..
            }
        )
    };
    let orders = outside.orders();
    let (crowd, others): (Vec<_>, Vec<_>) = orders.into_iter().partition(crowd);
    assert_eq!(others.len(), 3);
    let Some(Order::Show { title, .. }) = crowd.last() else {
        panic!("no group");
    };
    assert_eq!(title, "3 more programs have news");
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
    assert_eq!(shown(&mut test), Some(about));
    test.app.run(0, "client.palette.toggle");
    test.app.rest();
    assert_eq!(shown(&mut test), None);
}
