//! The onboarding block. The server only keeps the step, for every client: the pages are ours.

mod pairs;
mod view;

use crate::actions::Args;
use crate::agents;
use crate::core::kinds;
use crate::files::Place;
use crate::workspace::Workspace;
use dinorex_ui::{ColorScheme, Settings, update_settings};
use gpui::{App, Context, Entity, FocusHandle, Focusable, KeyDownEvent, Window};
use rex_client::{BlockEvent, BlockSpec};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Hello,
    Look,
    /// Rex for the coding agents.
    Agents,
    Keys,
}

impl Step {
    const ALL: [Self; 4] = [Self::Hello, Self::Look, Self::Agents, Self::Keys];

    /// The first step has no name on the server.
    fn name(self) -> &'static str {
        match self {
            Self::Hello => "",
            Self::Look => "look",
            Self::Agents => "agents",
            Self::Keys => "keys",
        }
    }

    /// Another client can have steps that we do not know.
    fn read(name: &str) -> Self {
        let mut all = Self::ALL.into_iter();
        all.find(|step| step.name() == name).unwrap_or(Self::Hello)
    }

    fn next(self) -> Option<Self> {
        Self::ALL.get(self as usize + 1).copied()
    }

    fn previous(self) -> Option<Self> {
        Self::ALL.get((self as usize).checked_sub(1)?).copied()
    }
}

pub struct Welcome {
    workspace: Entity<Workspace>,
    place: Place,
    step: Step,
    /// The steps that the server has not answered for: what it says meanwhile is old.
    sent: usize,
    focus: FocusHandle,
}

impl Focusable for Welcome {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Welcome {
    /// `workspace` is the one of the pane, that can be in the middle of an update.
    pub fn new(workspace: Entity<Workspace>, place: Place, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            workspace,
            place,
            step: Step::Hello,
            sent: 0,
            focus: cx.focus_handle(),
        };
        let agents = agents::shared(cx).clone();
        agents.update(cx, |agents, cx| agents.look(cx));
        cx.observe(&agents, |_, _, cx| cx.notify()).detach();
        this.ask("state", json!({}), cx);
        this
    }

    fn ask(&mut self, method: &'static str, args: Value, cx: &mut Context<Self>) {
        self.sent += 1;
        let (workspace, place) = (self.workspace.clone(), self.place.clone());
        cx.spawn(async move |this, cx| {
            let answer = workspace.read_with(cx, |workspace, cx| {
                let rex = workspace.core().read(cx).rex();
                rex.call_block(&place.session, &place.block, method, args)
            });
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| {
                this.sent -= 1;
                if let Ok(state) = answer {
                    this.follow(&state, cx);
                }
            });
        })
        .detach();
    }

    fn follow(&mut self, state: &Value, cx: &mut Context<Self>) {
        if self.sent == 0 {
            self.step = Step::read(state["step"].as_str().unwrap_or_default());
            cx.notify();
        }
    }

    pub fn block_event(&mut self, event: &BlockEvent, cx: &mut Context<Self>) {
        if let BlockEvent::Other { name, payload } = event
            && name == "step_changed"
        {
            self.follow(payload, cx);
        }
    }

    fn go_to(&mut self, step: Option<Step>, cx: &mut Context<Self>) {
        let Some(step) = step else { return };
        self.step = step;
        self.ask("set_step", json!({ "step": step.name() }), cx);
        cx.notify();
    }

    fn next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.step.next() {
            Some(step) => self.go_to(Some(step), cx),
            None => self.finish(window, cx),
        }
    }

    /// Leaves for a terminal: a new one when there is no other session.
    fn finish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let place = self.place.clone();
        self.workspace.update(cx, |workspace, cx| {
            let sessions = &workspace.core().read(cx).state().sessions;
            let is_only_one = sessions.iter().all(|session| session.id == place.session);
            if is_only_one {
                workspace.new_session(None, cx);
            }
            workspace.close_pane(&place.session, &place.block, window, cx);
        });
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        // A held key would run through all the pages.
        if event.is_held || modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        match (keystroke.key.as_str(), modifiers.shift) {
            ("space", true) | ("left", _) => self.go_to(self.step.previous(), cx),
            ("right", _) => self.go_to(self.step.next(), cx),
            ("space" | "enter", _) => self.next(window, cx),
            ("up", _) if self.step == Step::Look => change_scheme(false, cx),
            ("down", _) if self.step == Step::Look => change_scheme(true, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

const SCHEMES: [ColorScheme; 3] = [ColorScheme::Auto, ColorScheme::Light, ColorScheme::Dark];

fn change_scheme(forward: bool, cx: &mut App) {
    let now = Settings::get(cx).color_scheme;
    let now = SCHEMES.iter().position(|scheme| *scheme == now);
    let step = if forward { 1 } else { SCHEMES.len() - 1 };
    let next = SCHEMES[(now.unwrap_or(0) + step) % SCHEMES.len()];
    update_settings(cx, |settings| settings.color_scheme = next);
}

/// The action: goes to the onboarding that is open, or opens one in a session of its own.
pub fn open(w: &mut Workspace, _: &Args, _: &mut Window, cx: &mut Context<Workspace>) {
    show(w, cx);
}

pub fn show(w: &mut Workspace, cx: &mut Context<Workspace>) {
    let state = w.core().read(cx).state().clone();
    for session in &state.sessions {
        for tab in &session.windows {
            if tab.blocks().any(|block| block.flavor == kinds::WELCOME) {
                return w.go_to(&session.id, &tab.id, cx);
            }
        }
    }
    let block = BlockSpec::new(kinds::WELCOME);
    w.create_session(Some("Onboarding".into()), &block, cx);
}

pub fn cannot_open(_: &Args, w: &Workspace, cx: &App) -> Option<&'static str> {
    (!is_known(w, cx)).then_some("The server has no such type of block.")
}

pub fn is_known(w: &Workspace, cx: &App) -> bool {
    let catalog = &w.core().read(cx).state().catalog;
    catalog.block_type(kinds::WELCOME).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_follow_each_other() {
        assert_eq!(Step::Hello.previous(), None);
        assert_eq!(Step::Hello.next(), Some(Step::Look));
        assert_eq!(Step::Keys.next(), None);
        assert_eq!(Step::Keys.previous(), Some(Step::Agents));
        for step in Step::ALL {
            assert_eq!(Step::read(step.name()), step);
        }
        assert_eq!(Step::read("another client"), Step::Hello);
    }
}
