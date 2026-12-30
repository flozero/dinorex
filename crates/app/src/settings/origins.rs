//! The web origins that can use the Rex server of this computer. The server takes them when it
//! starts.

use super::pickers::{chosen, rows, save};
use super::screen::{Question, Screen};
use crate::core::Core;
use crate::core::origins::{allowed, every_site_under, in_words, missing, of, read};
use crate::core::server_process::Process;
use dinorex_ui::controls::{button, text_box};
use dinorex_ui::settings::list::{Setting, find};
use dinorex_ui::{PillKind, Settings, TextRole, Theme, Typography, listed};
use gpui::{
    App, AppContext, Context, Div, Entity, Hsla, IntoElement, ParentElement, Pixels, Render,
    SharedString, Styled, Task, WeakEntity, Window, div, px,
};
use gpui_base::input::{InputEvent, InputState};
use rex_client::Address;
use serde_json::json;
use std::rc::Rc;

const FIELD: Pixels = px(300.);

/// How the server that runs was started.
#[derive(Default)]
enum Start {
    /// It has not answered yet, or it is not of this computer.
    #[default]
    Unknown,
    /// Its process cannot be read.
    Hidden,
    /// With these origins, whoever started it.
    With {
        origins: Vec<String>,
        /// As dinorex does it, and not by systemd or by hand.
        is_ours: bool,
    },
}

pub struct Origins {
    screen: WeakEntity<Screen>,
    core: Entity<Core>,
    field: Entity<InputState>,
    /// Why what is typed cannot be allowed.
    problem: Option<&'static str>,
    start: Start,
    /// The run of the server that `start` is about.
    instance: Option<SharedString>,
    asking: Option<Task<()>>,
}

impl Origins {
    pub fn new(
        screen: WeakEntity<Screen>,
        core: Entity<Core>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = cx.new(|cx| InputState::new(window, cx).placeholder("https://example.com"));
        cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => this.add(window, cx),
            InputEvent::Change => {
                this.problem = None;
                cx.notify();
            }
            _ => {}
        })
        .detach();
        cx.observe(&core, |this, _, cx| this.follow(cx)).detach();
        let mut this = Self {
            screen,
            core,
            field,
            problem: None,
            start: Start::default(),
            instance: None,
            asking: None,
        };
        this.follow(cx);
        this
    }

    /// Looks at the server again when it is another one.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let core = self.core.read(cx);
        let state = core.state();
        let server = state.server.as_ref().filter(|_| state.is_connected());
        let instance = server.map(|server| server.instance_id.to_string().into());
        if self.instance == instance {
            return;
        }
        self.instance = instance;
        self.start = Start::Unknown;
        self.asking = None;
        let Address::Socket(socket) = core.address().clone() else {
            return;
        };
        if !core.is_same_computer() || self.instance.is_none() {
            return;
        }
        let status = core.rex().call("server.status", json!({}));
        self.asking = Some(cx.spawn(async move |this, cx| {
            let status = status.await.unwrap_or_default();
            let pid = status["pid"].as_u64().and_then(|pid| pid.try_into().ok());
            let start = pid.and_then(Process::read).map(|process| Start::With {
                origins: of(&process.arguments),
                is_ours: process.options(&socket).is_some(),
            });
            // It fails when the window has closed.
            let _ = this.update(cx, |this, cx| {
                this.start = start.unwrap_or(Start::Hidden);
                cx.notify();
            });
        }));
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let origin = match read(&self.field.read(cx).value()) {
            Ok(origin) => SharedString::from(origin),
            Err(problem) => {
                self.problem = Some(problem);
                return cx.notify();
            }
        };
        let clear = |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.field
                .update(cx, |field, cx| field.set_value("", window, cx));
        };
        let Some(name) = every_site_under(&origin) else {
            allow(origin, cx);
            return clear(self, window, cx);
        };
        let question = Question {
            title: format!("Allow Every Site Under {name}?").into(),
            text: format!(
                "Anyone who has a site under {name} can then control the terminals of this \
                 computer. Allow it only if all of {name} is yours."
            )
            .into(),
            button: "Allow All".into(),
            act: Rc::new(move |_, cx| allow(origin.clone(), cx)),
        };
        clear(self, window, cx);
        self.ask(question, window, cx);
    }

    fn restart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let core = self.core.clone();
        let sites = match &allowed(Settings::get(cx))[..] {
            [] => "no web site".to_owned(),
            origins => format!("only {}", in_words(origins)),
        };
        // It asks even without a session on screen: other clients can use the server.
        let question = Question {
            title: "Restart the Rex Server?".into(),
            text: format!(
                "Every program running in the sessions of this computer will stop, and so will \
                 copies and tunnels. The server then allows {sites}."
            )
            .into(),
            button: "Restart".into(),
            act: Rc::new(move |_, cx| core.update(cx, Core::restart_server)),
        };
        self.ask(question, window, cx);
    }

    fn ask(&self, question: Question, window: &mut Window, cx: &mut Context<Self>) {
        // The panel is in the middle of its own update when a click comes from it.
        let screen = self.screen.clone();
        window.defer(cx, move |window, cx| {
            // It fails when the window has closed.
            let _ = screen.update(cx, |screen, cx| screen.ask(question, window, cx));
        });
    }

    /// What the server that runs has and the list has not, or the other way round. And whether a
    /// restart from here changes it.
    fn difference(&self, cx: &App) -> Option<(String, bool)> {
        let (origins, is_ours) = match &self.start {
            Start::Unknown => return None,
            Start::Hidden => {
                let text = "dinorex cannot read which sites the Rex server allows now.";
                return Some((text.to_owned(), false));
            }
            Start::With { origins, is_ours } => (origins, *is_ours),
        };
        let allowed = allowed(Settings::get(cx));
        let (still, not_yet) = (missing(origins, &allowed), missing(&allowed, origins));
        let still = (!still.is_empty())
            .then(|| format!("The Rex server still allows {}.", in_words(&still)));
        let not_yet = (!not_yet.is_empty())
            .then(|| format!("The Rex server does not allow {} yet.", in_words(&not_yet)));
        let then = match is_ours {
            true => "It takes the list when it starts again.",
            false => "dinorex did not start it: its own options decide.",
        };
        let parts: Vec<_> = still.into_iter().chain(not_yet).collect();
        let has_some = !parts.is_empty();
        has_some.then(|| (format!("{} {then}", parts.join(" ")), is_ours))
    }
}

fn allow(origin: SharedString, cx: &mut App) {
    let mut origins = chosen(setting(), cx);
    if !origins.contains(&origin) {
        origins.push(origin);
        save(setting(), &origins, cx);
    }
}

fn setting() -> &'static Setting {
    find("developer.web_origins").expect("it is in the list")
}

/// The first line of the settings file that is not used.
fn mistake(cx: &App) -> Option<String> {
    let mut origins = listed(&Settings::get(cx).web_origins);
    origins.find_map(|origin| Some(format!("{origin} is not used. {}", read(origin).err()?)))
}

fn line(text: impl Into<SharedString>, color: Hsla) -> Div {
    let text = div().flex_1().min_w_0().child(text.into());
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .text_role(TextRole::Caption)
        .text_color(color)
        .child(text)
}

impl Render for Origins {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        let (quiet, wrong) = (theme.surfaces.text_secondary, theme.palette.danger);
        let add = button("add-origin", "Add", PillKind::Quiet)
            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx)));
        let field = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(text_box(&self.field, FIELD, window, cx))
            .child(add);
        let problem = self.problem.map(str::to_owned).or_else(|| mistake(cx));
        let difference = self.difference(cx).map(|(text, is_ours)| {
            let restart = is_ours.then(|| {
                button("restart-for-origins", "Restart…", PillKind::Quiet)
                    .on_click(cx.listener(|this, _, window, cx| this.restart(window, cx)))
            });
            line(text, quiet).children(restart)
        });
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(field)
            .children(problem.map(|problem| line(problem, wrong)))
            .children(rows(setting(), cx))
            .children(difference)
    }
}

#[cfg(test)]
impl Origins {
    pub fn type_one(&mut self, origin: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.field
            .update(cx, |field, cx| field.set_value(origin, window, cx));
        self.add(window, cx);
    }

    pub fn press_restart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.restart(window, cx);
    }

    /// What the page says: about what is typed, and about the server.
    pub fn says(&self, cx: &App) -> (Option<&'static str>, Option<String>) {
        (self.problem, self.difference(cx).map(|(text, _)| text))
    }
}
