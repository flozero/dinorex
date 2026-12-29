//! What programs tell the user, as notifications and sounds.
//!
//! [`Core`] sends the [`News`], [`rules`] decides, and this shows: in the window while the app is
//! in front, else on the desktop. A notification goes away when its pane is seen or closed, or
//! when its program does something else.

mod chime;
mod desktop;
mod open;
mod pace;
mod rules;
pub mod tailscale;
mod texts;

pub use desktop::{Click, Event, Notification, Order, Topic};
#[cfg(test)]
pub use open::open_pane;

use crate::core::{Core, Kind, News, Report, What};
use crate::hosts::{self, HERE};
use crate::shell;
use crate::windows;
use crate::workspace::Workspace;
use dinorex_ui::{Notice, NoticeKind, Settings, Sound};
use futures::StreamExt;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use gpui::{
    App, AppContext, BorrowAppContext, Context, Entity, Global, SharedString, Subscription, Task,
};
use pace::Pace;
use rex_client::{BlockId, SessionId};
use rules::{Crowd, Scene, Show, react};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

/// Two statuses at the same time make one sound.
const BETWEEN_SOUNDS: Duration = Duration::from_millis(700);

/// Where the notifications and the sounds go. Tests have their own.
pub struct Outputs {
    pub desktop: Sender<Order>,
    pub sounds: Sender<(Sound, f32)>,
    pub events: UnboundedReceiver<Event>,
}

impl Outputs {
    fn of_the_user() -> Self {
        let (sender, events) = unbounded();
        Self {
            desktop: desktop::start(None, sender),
            sounds: chime::start(),
            events,
        }
    }
}

struct Notifier {
    /// The hosts it listens to.
    cores: Vec<(Entity<Core>, [Subscription; 2])>,
    desktop: Sender<Order>,
    sounds: Sender<(Sound, f32)>,
    shown: HashMap<Topic, Shown>,
    crowd: Crowd,
    pace: Pace,
    /// Of the last order.
    turn: u64,
    last_sound: Option<Instant>,
    chosen: Chosen,
    tailscale: tailscale::Watch,
    _news: Vec<Subscription>,
}

/// What a notification on screen is about.
struct Shown {
    about: About,
    title: String,
    body: String,
    on_desktop: bool,
    /// The turn of what is on screen now.
    sent: Option<u64>,
    /// Sends what has changed since, in a moment.
    sending: Option<Task<()>>,
}

#[derive(Clone)]
enum About {
    Pane {
        core: Entity<Core>,
        session: SessionId,
        pane: BlockId,
        /// The status that it tells.
        kind: Option<Kind>,
    },
    /// The [`Core::unique`] of each pane.
    Crowd(HashSet<SharedString>),
    Tailscale,
}

/// What the settings say of the sounds.
#[derive(Clone, Copy, PartialEq)]
struct Chosen {
    volume: f32,
    /// Of what works, waits, has failed and is done.
    sounds: [Sound; 4],
}

impl Chosen {
    fn new(settings: &Settings) -> Self {
        let Settings {
            when_working,
            when_blocked,
            when_failed,
            when_done,
            ..
        } = settings;
        Self {
            volume: settings.sound_volume,
            sounds: [when_working, when_blocked, when_failed, when_done].map(|when| when.sound),
        }
    }
}

struct Shared(Entity<Notifier>);

impl Global for Shared {}

pub fn start(cx: &mut App) {
    start_with(Outputs::of_the_user(), cx);
}

pub fn start_with(outputs: Outputs, cx: &mut App) {
    let Outputs {
        desktop,
        sounds,
        mut events,
    } = outputs;
    let hosts = hosts::shared(cx).clone();
    let notifier = cx.new(|cx| Notifier {
        _news: vec![
            cx.observe(&hosts, |this: &mut Notifier, _, cx| this.follow_hosts(cx)),
            cx.observe_global::<Settings>(|this, cx| this.try_sound(cx)),
            cx.on_app_quit(|this, cx| {
                this.close_all(cx);
                async {}
            }),
        ],
        cores: Vec::new(),
        desktop,
        sounds,
        shown: HashMap::new(),
        crowd: Crowd::default(),
        pace: Pace::default(),
        turn: 0,
        last_sound: None,
        chosen: Chosen::new(Settings::get(cx)),
        tailscale: Default::default(),
    });
    notifier.update(cx, |this, cx| this.follow_hosts(cx));
    cx.set_global(Shared(notifier.clone()));
    cx.spawn(async move |cx| {
        while let Some(event) = events.next().await {
            notifier.update(cx, |this, cx| match event {
                Event::Clicked(click) => this.click(click, cx),
                Event::Gone(topic, turn) => this.forget(&topic, turn),
            });
        }
    })
    .detach();
}

/// Takes away the notifications that say nothing new any more. Call it when what is on screen
/// has changed.
pub fn tidy(cx: &mut App) {
    cx.defer(|cx| {
        if cx.has_global::<Shared>() {
            cx.update_global(|shared: &mut Shared, cx| {
                shared.0.update(cx, |this, cx| this.tidy(cx))
            });
        }
    });
}

impl Notifier {
    /// Listens to the hosts that are connected now.
    fn follow_hosts(&mut self, cx: &mut Context<Self>) {
        let now: Vec<_> = hosts::cores(cx).cloned().collect();
        self.cores.retain(|(core, _)| now.contains(core));
        for core in now {
            if self.cores.iter().any(|(known, _)| *known == core) {
                continue;
            }
            let news = cx.subscribe(&core, |this, core, news: &News, cx| {
                this.hear(&core, news, cx)
            });
            let changes = cx.observe(&core, |this, _, cx| this.tidy(cx));
            if *core.read(cx).host() == HERE && core.read(cx).is_same_computer() {
                self.follow_tailscale(&core, cx);
            }
            self.cores.push((core, [news, changes]));
        }
        self.tidy(cx);
    }

    fn hear(&mut self, core: &Entity<Core>, news: &News, cx: &mut Context<Self>) {
        let front = windows::front(cx);
        let watches =
            |front: &Entity<Workspace>| watches(front, core, &news.session, &news.block, cx);
        let scene = Scene {
            in_front: front.is_some(),
            watched: front.as_ref().is_some_and(watches),
            muted: core.read(cx).marks().is_muted(&news.tab),
        };
        if news.what == What::Bell {
            if !scene.watched && !scene.muted {
                let pane = news.block.clone();
                core.update(cx, |core, cx| {
                    core.mark(cx, |marks| marks.set_unread(&pane))
                });
            }
            return;
        }
        let host = core.read(cx).host().clone();
        let topic = match news.what {
            What::Notification { .. } => Topic::Said(host, news.block.clone()),
            _ => Topic::Status(host, news.block.clone()),
        };
        self.drop_closed_notices(cx);
        // The message of what is already told.
        if matches!(news.what, What::Message(_)) {
            if let Some(shown) = self.shown.get(&topic) {
                let on_desktop = shown.on_desktop;
                self.show(topic, core, news, on_desktop, cx);
            }
            return;
        }
        let reaction = react(&news.what, scene, Settings::get(cx));
        self.play(reaction.sound, cx);
        let on_desktop = match reaction.show {
            Show::Nothing => return self.withdraw(&topic, cx),
            Show::InApp => false,
            Show::Desktop => true,
        };
        let pane = core.read(cx).unique(&news.block);
        let is_new = !self.shown.contains_key(&topic);
        if is_new && self.crowd.joins(&pane, Instant::now()) {
            return self.show_crowd(pane, on_desktop, cx);
        }
        self.show(topic, core, news, on_desktop, cx);
    }

    /// The user hears what a change of the settings does.
    fn try_sound(&mut self, cx: &App) {
        let settings = Settings::get(cx);
        let before = std::mem::replace(&mut self.chosen, Chosen::new(settings));
        if self.chosen == before || !settings.sounds {
            return;
        }
        let pairs = self.chosen.sounds.into_iter().zip(before.sounds);
        let mut changed = pairs
            .filter(|(now, before)| now != before)
            .map(|(now, _)| now);
        let sound = changed.next().unwrap_or(Sound::Attention);
        send_sound(&self.sounds, sound, cx);
    }

    fn play(&mut self, sound: Sound, cx: &App) {
        let is_late = |last: Instant| last.elapsed() > BETWEEN_SOUNDS;
        if sound != Sound::None && self.last_sound.is_none_or(is_late) {
            self.last_sound = Some(Instant::now());
            send_sound(&self.sounds, sound, cx);
        }
    }

    fn show(
        &mut self,
        topic: Topic,
        core: &Entity<Core>,
        news: &News,
        on_desktop: bool,
        cx: &mut Context<Self>,
    ) {
        let Some((title, body)) = texts::texts(news, core.read(cx), cx) else {
            return;
        };
        let kind = match &news.what {
            What::Status(report) | What::Message(report) => Some(report.kind),
            _ => None,
        };
        let about = About::Pane {
            core: core.clone(),
            session: news.session.clone(),
            pane: news.block.clone(),
            kind,
        };
        self.put(topic, about, (title, body), on_desktop, cx);
    }

    /// One notification for all the ones that come together.
    fn show_crowd(&mut self, pane: SharedString, on_desktop: bool, cx: &mut Context<Self>) {
        let mut panes = match self.shown.get(&Topic::Crowd).map(|shown| &shown.about) {
            Some(About::Crowd(panes)) => panes.clone(),
            _ => HashSet::new(),
        };
        panes.insert(pane);
        let title = match panes.len() {
            1 => "1 more program has news".to_owned(),
            count => format!("{count} more programs have news"),
        };
        let body = "Open the list of the activity".to_owned();
        let about = About::Crowd(panes);
        self.put(Topic::Crowd, about, (title, body), on_desktop, cx);
    }

    /// Shows it now, or in a moment when this topic has just changed.
    fn put(
        &mut self,
        topic: Topic,
        about: About,
        (title, body): (String, String),
        on_desktop: bool,
        cx: &mut Context<Self>,
    ) {
        let before = self.shown.get(&topic);
        // It may have been told at the other place.
        if before.is_some_and(|before| before.on_desktop != on_desktop) {
            self.withdraw(&topic, cx);
        }
        let wait = self.pace.wait(&topic, cx.background_executor().now());
        let sending = (!wait.is_zero()).then(|| {
            let (timer, topic) = (cx.background_executor().timer(wait), topic.clone());
            cx.spawn(async move |this, cx| {
                timer.await;
                // It fails only when the app is closing.
                let _ = this.update(cx, |this, cx| this.send(topic, cx));
            })
        });
        let shown = Shown {
            about,
            title,
            body,
            on_desktop,
            sent: self.shown.get(&topic).and_then(|before| before.sent),
            sending,
        };
        self.shown.insert(topic.clone(), shown);
        if wait.is_zero() {
            self.send(topic, cx);
        }
    }

    fn send(&mut self, topic: Topic, cx: &mut Context<Self>) {
        let Some(shown) = self.shown.get_mut(&topic) else {
            return;
        };
        self.pace.changed(&topic, cx.background_executor().now());
        self.turn += 1;
        shown.sent = Some(self.turn);
        shown.sending = None;
        let (title, body) = (shown.title.clone(), shown.body.clone());
        if shown.on_desktop {
            let order = Order::Show(Notification {
                topic,
                turn: self.turn,
                title,
                body,
            });
            // It fails only if the thread has panicked.
            let _ = self.desktop.send(order);
            return;
        }
        let icon = match shown.about {
            About::Pane {
                kind: Some(Kind::Done),
                ..
            } => NoticeKind::Done,
            About::Pane {
                kind: Some(Kind::Failed),
                ..
            }
            | About::Tailscale => NoticeKind::Warning,
            _ => NoticeKind::Info,
        };
        let notice = Notice::new(icon, title)
            .detail(body)
            .about(notice_topic(&topic))
            .button("Show", move |_, cx| open(topic.clone(), cx));
        shell::notify(notice, cx);
    }

    /// The desktop has closed what it showed at this turn.
    fn forget(&mut self, topic: &Topic, turn: u64) {
        let Some(shown) = self.shown.get_mut(topic) else {
            return;
        };
        if shown.sent != Some(turn) {
            return;
        }
        shown.sent = None;
        if shown.sending.is_none() {
            self.shown.remove(topic);
        }
    }

    /// Nothing tells when a notice of a window is over.
    fn drop_closed_notices(&mut self, cx: &App) {
        self.shown.retain(|topic, shown| {
            // One sent a moment ago is not in its window yet.
            let is_recent = !self
                .pace
                .wait(topic, cx.background_executor().now())
                .is_zero();
            shown.on_desktop || is_recent || shell::has_notice(&notice_topic(topic), cx)
        });
    }

    fn withdraw(&mut self, topic: &Topic, cx: &mut Context<Self>) {
        let Some(shown) = self.shown.remove(topic) else {
            return;
        };
        match (shown.sent, shown.on_desktop) {
            (None, _) => {}
            (Some(_), true) => drop(self.desktop.send(Order::Close(topic.clone()))),
            (Some(_), false) => shell::dismiss(notice_topic(topic), cx),
        }
    }

    fn tidy(&mut self, cx: &mut Context<Self>) {
        if self.shown.is_empty() {
            return;
        }
        let front = windows::front(cx);
        let is_old = |shown: &Shown| {
            let (of, pane, kind) = match &shown.about {
                About::Pane {
                    core, pane, kind, ..
                } => (core, pane, kind),
                // The crowd is about the whole app.
                About::Crowd(_) => return shown.on_desktop && front.is_some(),
                About::Tailscale => return false,
            };
            if !self.cores.iter().any(|(known, _)| known == of) {
                return true;
            }
            let core = of.read(cx);
            // A pane that has closed, not one that waits for the connection.
            let Some(session) = core.state().session_of(pane) else {
                return core.state().is_connected();
            };
            let now = core.report(pane).map(|report: Report| report.kind);
            let watches = |front: &Entity<Workspace>| watches(front, of, &session.id, pane, cx);
            front.as_ref().is_some_and(watches) || kind.is_some_and(|kind| now != Some(kind))
        };
        let old = self.shown.iter().filter(|(_, shown)| is_old(shown));
        let old: Vec<_> = old.map(|(topic, _)| topic.clone()).collect();
        for topic in old {
            self.withdraw(&topic, cx);
        }
    }

    /// Nobody would answer a click.
    fn close_all(&mut self, cx: &mut Context<Self>) {
        let all: Vec<_> = self.shown.keys().cloned().collect();
        for topic in all {
            self.withdraw(&topic, cx);
        }
    }

    fn click(&mut self, click: Click, cx: &mut Context<Self>) {
        let Some(shown) = self.shown.get(&click.topic) else {
            return;
        };
        let about = shown.about.clone();
        self.withdraw(&click.topic, cx);
        match about {
            About::Pane {
                core,
                session,
                pane,
                ..
            } => open::open_pane(core, session, pane, click.token, cx),
            About::Crowd(_) => open::open_activity(click.token, cx),
            About::Tailscale => open::open_server_page(click.token, cx),
        }
    }
}

/// Whether the user looks at this pane in the window in front.
fn watches(
    front: &Entity<Workspace>,
    core: &Entity<Core>,
    session: &SessionId,
    pane: &BlockId,
    cx: &App,
) -> bool {
    let front = front.read(cx);
    front.core() == core && front.is_watched(session, pane, cx)
}

/// The button of a notice does the same as a click on the desktop.
fn open(topic: Topic, cx: &mut App) {
    let click = Click { topic, token: None };
    let notifier = cx.global::<Shared>().0.clone();
    notifier.update(cx, |this, cx| this.click(click, cx));
}

fn send_sound(sounds: &Sender<(Sound, f32)>, sound: Sound, cx: &App) {
    // It fails only if the thread has panicked.
    let _ = sounds.send((sound, Settings::get(cx).sound_volume));
}

fn notice_topic(topic: &Topic) -> String {
    match topic {
        Topic::Status(host, pane) => format!("status {host} {pane}"),
        Topic::Said(host, pane) => format!("said {host} {pane}"),
        Topic::Crowd => "crowd".to_owned(),
        Topic::Tailscale => "tailscale".to_owned(),
    }
}
