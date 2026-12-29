//! What programs tell the user, as notifications and sounds.
//!
//! [`Core`] sends the [`News`], [`rules`] decides, and this shows: in the window while the app is
//! in front, else on the desktop. A notification goes away when its pane is seen or closed, or
//! when its program does something else.

mod chime;
mod desktop;
mod rules;

pub use desktop::{Click, Order, Topic};

use crate::core::{Core, Kind, News, Report, What};
use crate::hosts;
use crate::shell::{self, Shell};
use crate::windows;
use dinorex_ui::{Notice, NoticeKind, Settings, Sound};
use futures::StreamExt;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use gpui::{App, AppContext, BorrowAppContext, Context, Entity, Global, Subscription};
use rex_client::{BlockId, SessionId};
use rules::{Crowd, Scene, Show, react, sentence};
use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

/// Two statuses at the same time make one sound.
const BETWEEN_SOUNDS: Duration = Duration::from_millis(700);

/// Where the notifications and the sounds go. Tests have their own.
pub struct Outputs {
    pub desktop: Sender<Order>,
    pub sounds: Sender<(Sound, f32)>,
    pub clicks: UnboundedReceiver<Click>,
}

impl Outputs {
    fn of_the_user() -> Self {
        let (sender, clicks) = unbounded();
        Self {
            desktop: desktop::start(None, sender),
            sounds: chime::start(),
            clicks,
        }
    }
}

struct Notifier {
    /// The client of each host, and what follows it.
    cores: Vec<(Entity<Core>, [Subscription; 2])>,
    desktop: Sender<Order>,
    sounds: Sender<(Sound, f32)>,
    shown: HashMap<Topic, Shown>,
    crowd: Crowd,
    /// How many panes the notification of the crowd is about.
    crowd_size: usize,
    last_sound: Option<Instant>,
    chosen: Chosen,
    _news: Vec<Subscription>,
}

/// What a notification on screen is about.
struct Shown {
    core: Entity<Core>,
    session: SessionId,
    pane: Option<BlockId>,
    /// The status that it tells.
    kind: Option<Kind>,
    on_desktop: bool,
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
        mut clicks,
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
        crowd_size: 0,
        last_sound: None,
        chosen: Chosen::new(Settings::get(cx)),
    });
    notifier.update(cx, |this, cx| this.follow_hosts(cx));
    cx.set_global(Shared(notifier.clone()));
    cx.spawn(async move |cx| {
        while let Some(click) = clicks.next().await {
            notifier.update(cx, |this, cx| this.click(click, cx));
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
            self.cores.push((core, [news, changes]));
        }
        self.tidy(cx);
    }

    fn hear(&mut self, core: &Entity<Core>, news: &News, cx: &mut Context<Self>) {
        let host = core.read(cx).host().clone();
        let front = windows::front_tab(cx);
        let scene = Scene {
            in_front: front.is_some(),
            watched: front.flatten() == Some((host.clone(), news.tab.clone())),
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
        let topic = match news.what {
            What::Notification { .. } => Topic::Said(host, news.block.clone()),
            _ => Topic::Status(host, news.block.clone()),
        };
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
        let is_new = !self.shown.contains_key(&topic);
        if is_new && self.crowd.joins(Instant::now()) {
            return self.show_crowd(core, news, on_desktop, cx);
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
        let Some((title, body)) = texts(core.read(cx), news, cx) else {
            return;
        };
        let kind = match &news.what {
            What::Status(report) | What::Message(report) => Some(report.kind),
            _ => None,
        };
        let shown = Shown {
            core: core.clone(),
            session: news.session.clone(),
            pane: Some(news.block.clone()),
            kind,
            on_desktop,
        };
        self.put(topic, shown, title, body, cx);
    }

    /// One notification for all the ones that come together.
    fn show_crowd(
        &mut self,
        core: &Entity<Core>,
        news: &News,
        on_desktop: bool,
        cx: &mut Context<Self>,
    ) {
        self.crowd_size = match self.shown.contains_key(&Topic::Crowd) {
            true => self.crowd_size + 1,
            false => 1,
        };
        let title = match self.crowd_size {
            1 => "1 more program has news".to_owned(),
            count => format!("{count} more programs have news"),
        };
        let shown = Shown {
            core: core.clone(),
            session: news.session.clone(),
            pane: None,
            kind: None,
            on_desktop,
        };
        let body = "Open the list of the activity".to_owned();
        self.put(Topic::Crowd, shown, title, body, cx);
    }

    fn put(
        &mut self,
        topic: Topic,
        shown: Shown,
        title: String,
        body: String,
        cx: &mut Context<Self>,
    ) {
        // It may have been told at the other place.
        if self
            .shown
            .get(&topic)
            .is_some_and(|before| before.on_desktop != shown.on_desktop)
        {
            self.withdraw(&topic, cx);
        }
        if shown.on_desktop {
            let topic = topic.clone();
            let _ = self.desktop.send(Order::Show { topic, title, body });
        } else {
            let icon = match shown.kind {
                Some(Kind::Done) => NoticeKind::Done,
                Some(Kind::Failed) => NoticeKind::Warning,
                _ => NoticeKind::Info,
            };
            let clicked = topic.clone();
            let notice = Notice::new(icon, title)
                .detail(body.replace('\n', " · "))
                .about(notice_topic(&topic))
                .button("Show", move |_, cx| open(clicked.clone(), cx));
            shell::notify(notice, cx);
        }
        self.shown.insert(topic, shown);
    }

    fn withdraw(&mut self, topic: &Topic, cx: &mut Context<Self>) {
        let Some(shown) = self.shown.remove(topic) else {
            return;
        };
        if shown.on_desktop {
            let _ = self.desktop.send(Order::Close(topic.clone()));
        } else {
            shell::dismiss(notice_topic(topic), cx);
        }
    }

    fn tidy(&mut self, cx: &mut Context<Self>) {
        if self.shown.is_empty() {
            return;
        }
        let front = windows::front_tab(cx);
        let is_old = |shown: &Shown| {
            if !self.cores.iter().any(|(core, _)| *core == shown.core) {
                return true;
            }
            let core = shown.core.read(cx);
            let Some(pane) = &shown.pane else {
                // The crowd is about the whole app.
                return shown.on_desktop && front.is_some();
            };
            // A pane that has closed, not one that waits for the connection.
            let session = core.state().session_of(pane);
            let Some(tab) = session.and_then(|session| session.window_of(pane)) else {
                return core.state().is_connected();
            };
            let now = core.report(pane).map(|report: Report| report.kind);
            front
                .as_ref()
                .and_then(Option::as_ref)
                .is_some_and(|(host, front)| host == core.host() && *front == tab.id)
                || shown.kind.is_some_and(|kind| now != Some(kind))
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

    /// Shows the pane of a notification. A pane that has closed leaves its session.
    fn click(&mut self, click: Click, cx: &mut Context<Self>) {
        let Some(shown) = self.shown.get(&click.topic) else {
            return;
        };
        let (session, pane) = (shown.session.clone(), shown.pane.clone());
        let host = shown.core.read(cx).host().clone();
        self.withdraw(&click.topic, cx);
        cx.defer(move |cx| {
            // The app may be hidden.
            if windows::last_normal(cx).is_none() {
                windows::show(cx);
            }
            let window = windows::last_normal(cx).and_then(|window| window.downcast::<Shell>());
            let Some(window) = window else { return };
            // It fails only when the window has just closed.
            let _ = window.update(cx, |shell, window, cx| {
                if let Some(token) = click.token {
                    gpui_linux::set_activation_token(token);
                }
                window.activate_window();
                shell.workspace.update(cx, |workspace, cx| {
                    workspace.close_settings(window, cx);
                    if pane.is_some() {
                        workspace.enter_host(&host, window, cx);
                    }
                    match pane {
                        Some(pane) if workspace.has_pane(&session, &pane, cx) => {
                            workspace.go_to_pane(&session, &pane, cx)
                        }
                        Some(_) => workspace.show_session(&session, cx),
                        None => workspace.show_activity(window, cx),
                    }
                });
            });
        });
    }
}

/// The first line and the others. The last one says where it comes from.
fn texts(core: &Core, news: &News, cx: &App) -> Option<(String, String)> {
    let session = core.state().session(&news.session)?;
    let block = session.block(&news.block)?;
    let tab = session.window(&news.tab)?;
    let mut place = format!("{} · {}", core.tab(tab).title.plain(), session.label);
    if *core.host() != hosts::HERE {
        place = format!("{place} · {}", hosts::name_of(core.host(), cx));
    }
    let with_place = |text: &str| match text {
        "" => place.clone(),
        text => format!("{text}\n{place}"),
    };
    Some(match &news.what {
        What::Status(report) | What::Message(report) => {
            let message = report.message.as_deref().unwrap_or_default();
            let name = core.program_name(block);
            (sentence(&name, report), with_place(message))
        }
        What::Notification { title, body } if title.is_empty() => {
            (core.program_name(block).to_string(), with_place(body))
        }
        What::Notification { title, body } => (title.clone(), with_place(body)),
        What::Bell => return None,
    })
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
    }
}
