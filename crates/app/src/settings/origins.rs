//! The web origins that can use the Rex server of this computer. The server takes them when it
//! starts.

use super::pickers::{chosen, rows, save};
use super::screen::{Question, Screen};
use crate::core::Core;
use crate::core::origins::{allowed, are_ours, of, read};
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
    /// As dinorex does it, with these options.
    With(Vec<String>),
    /// By systemd, or by hand.
    Otherwise,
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
            let Ok(status) = status.await else { return };
            let pid = status["pid"].as_u64().and_then(|pid| pid.try_into().ok());
            let options = pid.and_then(|pid| Process::read(pid)?.options(&socket));
            // It fails when the window has closed.
            let _ = this.update(cx, |this, cx| {
                this.start = options.map_or(Start::Otherwise, Start::With);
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
        let mut origins = chosen(setting(), cx);
        if !origins.contains(&origin) {
            origins.push(origin);
            save(setting(), &origins, cx);
        }
        self.field
            .update(cx, |field, cx| field.set_value("", window, cx));
    }

    fn restart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let core = self.core.clone();
        if core.read(cx).state().sessions.is_empty() {
            return core.update(cx, Core::restart_server);
        }
        let question = Question {
            title: "Restart the Rex Server?".into(),
            text: "Every program running in the sessions of this computer will stop.".into(),
            button: "Restart".into(),
            act: Rc::new(move |_, cx| core.update(cx, Core::restart_server)),
        };
        // The panel is in the middle of its own update when a click comes from it.
        let screen = self.screen.clone();
        window.defer(cx, move |window, cx| {
            // It fails when the window has closed.
            let _ = screen.update(cx, |screen, cx| screen.ask(question, window, cx));
        });
    }

    /// What the server that runs has, when it is not the list.
    fn difference(&self, cx: &App) -> Option<Difference> {
        let allowed = allowed(Settings::get(cx));
        match &self.start {
            Start::Unknown => None,
            Start::With(options) if of(options) == allowed => None,
            Start::With(options) if are_ours(options, &self.core.read(cx).given_origins) => {
                Some(Difference::Waits)
            }
            Start::Otherwise if allowed.is_empty() => None,
            Start::With(_) | Start::Otherwise => Some(Difference::OwnOptions),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Difference {
    /// The server must start again to have the list.
    Waits,
    OwnOptions,
}

impl Difference {
    fn text(self) -> &'static str {
        match self {
            Self::Waits => "The Rex server has this list once it starts again.",
            Self::OwnOptions => {
                "dinorex did not start this Rex server: the options of the server decide."
            }
        }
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
        let difference = self.difference(cx).map(|difference| {
            let restart = (difference == Difference::Waits).then(|| {
                button("restart-for-origins", "Restart…", PillKind::Quiet)
                    .on_click(cx.listener(|this, _, window, cx| this.restart(window, cx)))
            });
            line(difference.text(), quiet).children(restart)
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
    pub fn says(&self, cx: &App) -> (Option<&'static str>, Option<&'static str>) {
        (self.problem, self.difference(cx).map(Difference::text))
    }
}
