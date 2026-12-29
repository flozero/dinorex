//! The rows of the agents, for the settings and for the onboarding.

use super::skill::Agent;
use super::{Agents, Change, Setup, shared};
use crate::settings::short;
use dinorex_ui::controls::{SettingRow, button, setting_row, switch};
use dinorex_ui::{PillKind, TextRole, Theme, Typography};
use gpui::{
    AnyElement, App, Div, IntoElement, ParentElement, SharedString, Styled, Window, div, px,
};
use std::rc::Rc;

/// Asks before Rex leaves the agent with this id.
pub type AskToRemove = Rc<dyn Fn(&str, &mut Window, &mut App)>;

fn name(id: &str) -> &str {
    match id {
        "claude" => "Claude Code",
        "codex" => "Codex",
        "opencode" => "OpenCode",
        "pi" => "Pi",
        "agy" => "Antigravity CLI",
        // A newer Rex can know more of them.
        other => other,
    }
}

/// `a`, `a and b`, `a, b and c`.
fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

fn files(agent: &Agent) -> String {
    let paths: Vec<_> = agent.paths().iter().map(|path| short(path)).collect();
    listed(&paths)
}

/// A row for each agent. Without `on_remove` there is no button to remove Rex.
pub fn list(on_remove: Option<AskToRemove>, cx: &App) -> Vec<SettingRow> {
    let agents = shared(cx).read(cx);
    if let Some(failure) = &agents.failure {
        return vec![setting_row("Agents cannot be set up").about(failure.clone())];
    }
    if agents.all.is_none() {
        return vec![setting_row("Looking for agents…")];
    }
    let rows = agents.all().iter();
    rows.map(|agent| row(agent, agents, on_remove.clone(), cx))
        .collect()
}

fn row(agent: &Agent, agents: &Agents, on_remove: Option<AskToRemove>, cx: &App) -> SettingRow {
    let palette = &Theme::get(cx).palette;
    let setup = agent.setup();
    let is_changing = agents.changing.contains(&agent.id);
    let (state, color) = match setup {
        _ if is_changing => ("Working…", palette.content_secondary),
        _ if !agent.is_here => ("Not found", palette.content_tertiary),
        Setup::None => ("", palette.content_secondary),
        Setup::Done => ("Set up", palette.success),
        Setup::Old => ("Needs an update", palette.warning),
        Setup::Broken => ("Cannot be read", palette.danger),
    };
    let can_set_up = agent.is_here && matches!(setup, Setup::None | Setup::Old);
    let set_up = can_set_up.then(|| {
        let id = agent.id.clone();
        let label = match setup {
            Setup::Old => "Update",
            _ => "Set Up",
        };
        button(format!("set-up-{id}"), label, PillKind::Tinted)
            .disabled(agents.is_changing())
            .on_click(move |_, _, cx| change(Change::SetUp, vec![id.clone()], cx))
    });
    let has_rex = matches!(setup, Setup::Done | Setup::Old);
    // What an agent that is gone shares with another one is for that one.
    let has_own = agent.is_here || agent.has_its_own(agents.all());
    let can_remove = has_rex && has_own;
    let remove = on_remove.filter(|_| can_remove).map(|ask| {
        let id = agent.id.clone();
        button(format!("remove-{id}"), "Remove…", PillKind::Quiet)
            .disabled(agents.is_changing())
            .on_click(move |_, window, cx| ask(&id, window, cx))
    });
    let state = div()
        .text_role(TextRole::Caption)
        .text_color(color)
        .child(state);
    let control = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(state)
        .children(set_up)
        .children(remove);
    let row = setting_row(name(&agent.id).to_owned())
        .about(about(agent, setup, has_own))
        .control(control);
    match notes(agent, agents, cx) {
        Some(notes) => row.below(notes),
        None => row,
    }
}

/// The files, when they matter.
fn about(agent: &Agent, setup: Setup, has_own: bool) -> String {
    match setup {
        _ if !has_own => String::new(),
        Setup::Done => format!("In {}", files(agent)),
        Setup::Broken => files(agent),
        Setup::None | Setup::Old => format!("Changes {}", files(agent)),
    }
}

/// What the user must know or do.
fn notes(agent: &Agent, agents: &Agents, cx: &App) -> Option<Div> {
    let palette = &Theme::get(cx).palette;
    let note = |text: SharedString, color| {
        let note = div().text_role(TextRole::Caption).text_color(color);
        note.child(text).into_any_element()
    };
    let mut notes: Vec<AnyElement> = Vec::new();
    let problem = agents.problem.as_ref().filter(|(id, _)| *id == agent.id);
    if let Some((_, problem)) = problem {
        notes.push(note(problem.clone(), palette.danger));
    } else {
        let error = agent.items.iter().find_map(|item| item.error.clone());
        notes.extend(error.map(|error| note(error.into(), palette.danger)));
        if agent.is_here && agent.has_foreign() {
            let text = "Another skill named rex is there. It stays as it is.";
            notes.push(note(text.into(), palette.warning));
        }
    }
    if agent.is_here && agent.id == "codex" && agent.setup() == Setup::Done {
        let text = "Codex asks once for the hook: type /hooks in it.";
        notes.push(note(text.into(), palette.content_secondary));
    }
    let has_some = !notes.is_empty();
    has_some.then(|| div().flex().flex_col().gap(px(2.)).children(notes))
}

/// The question before Rex leaves an agent: a title and a text.
pub fn removal(id: &str, cx: &App) -> (String, String) {
    let agents = shared(cx).read(cx).all();
    let title = format!("Remove Rex from {}?", name(id));
    let Some(agent) = agents.iter().find(|agent| agent.id == id) else {
        return (title, String::new());
    };
    let paths = agent.paths();
    let others = agents.iter().filter(|other| {
        let shares = other.paths().iter().any(|path| paths.contains(path));
        other.id != id && other.is_here && other.setup() != Setup::None && shares
    });
    let others: Vec<_> = others.map(|other| name(&other.id).to_owned()).collect();
    let mut text = format!(
        "Changes {}. Only what Rex added goes away, and a copy of the files is kept.",
        files(agent)
    );
    if !others.is_empty() {
        text += &format!(
            " {} will need an update after it: they share the skill.",
            listed(&others)
        );
    }
    (title, text)
}

/// `None` while no agent is set up.
pub fn names_row(cx: &App) -> Option<SettingRow> {
    let agents = shared(cx).read(cx);
    let ids = agents.set_up();
    let set_up = agents.all().iter().filter(|agent| ids.contains(&agent.id));
    let choices: Vec<_> = set_up.filter_map(|agent| agent.names_sessions).collect();
    if choices.is_empty() {
        return None;
    }
    let on = choices.iter().all(|names| *names);
    let control = switch("name-sessions", on)
        .name("Agents name sessions")
        .disabled(agents.is_changing())
        .on_change(move |on, _, cx| change(Change::NameSessions(on), ids.clone(), cx));
    let row = setting_row("Agents name sessions")
        .about("After the task they work on. Changes the files of the agents that are set up.")
        .control(control);
    Some(row)
}

pub fn change(change: Change, agents: Vec<String>, cx: &mut App) {
    let shared = shared(cx).clone();
    shared.update(cx, |all, cx| all.change(change, agents, cx));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_put_in_a_sentence() {
        let names = |names: &[&str]| {
            let names: Vec<_> = names.iter().map(|name| (*name).to_owned()).collect();
            listed(&names)
        };
        assert_eq!(names(&["a"]), "a");
        assert_eq!(names(&["a", "b"]), "a and b");
        assert_eq!(names(&["a", "b", "c"]), "a, b and c");
    }
}
