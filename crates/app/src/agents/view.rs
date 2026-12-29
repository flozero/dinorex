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

fn files(agents: &[&Agent]) -> String {
    let mut files = Vec::new();
    for path in agents.iter().flat_map(|agent| agent.paths()) {
        let file = short(&path);
        if !files.contains(&file) {
            files.push(file);
        }
    }
    listed(&files)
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
    let setup = agent.setup(agents.all());
    let is_changing = agents.changing.contains(&agent.id);
    let (state, color) = match setup {
        _ if is_changing => ("Working…", palette.content_secondary),
        _ if !agent.is_here => ("Not found", palette.content_tertiary),
        Setup::None | Setup::OnlyShared => ("", palette.content_secondary),
        // It can be there for another agent: nobody knows for whom.
        Setup::Done if !agent.has_its_own(agents.all()) => ("Has the skill", palette.success),
        Setup::Done => ("Set up", palette.success),
        Setup::Partial => ("Incomplete", palette.warning),
        Setup::Old => ("Needs an update", palette.warning),
        Setup::Broken => ("Cannot be read", palette.danger),
    };
    let label = match setup {
        Setup::None | Setup::OnlyShared => Some("Set Up"),
        Setup::Partial => Some("Complete"),
        Setup::Old => Some("Update"),
        Setup::Done | Setup::Broken => None,
    };
    let set_up = label.filter(|_| agent.is_here).map(|label| {
        let id = agent.id.clone();
        button(format!("set-up-{id}"), label, PillKind::Tinted)
            .disabled(agents.is_changing())
            .on_click(move |_, _, cx| change(Change::SetUp, vec![id.clone()], cx))
    });
    // What an agent that is gone shares with another one is for that one.
    let has_own = agent.is_here || agent.has_its_own(agents.all());
    let can_remove = setup.is_chosen() && has_own;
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
        Setup::Done => format!("In {}", files(&[agent])),
        Setup::Broken => files(&[agent]),
        _ => format!("Changes {}", files(&[agent])),
    }
}

fn names(agents: &[&Agent]) -> String {
    let names = agents.iter().map(|agent| name(&agent.id).to_owned());
    listed(&names.collect::<Vec<_>>())
}

/// What the agent has because of others, or does not have any more.
fn shared_words(agent: &Agent, all: &[Agent]) -> Option<String> {
    let sharers = names(&agent.sharers(all));
    match agent.setup(all) {
        Setup::OnlyShared if sharers.is_empty() => {
            Some("The skill is there, but not the hook.".to_owned())
        }
        Setup::OnlyShared => Some(format!(
            "It reads the skill that it shares with {sharers}, but has no hook."
        )),
        Setup::Done | Setup::Old if !sharers.is_empty() => {
            Some(format!("It shares the skill with {sharers}."))
        }
        _ => None,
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
    let shared = shared_words(agent, agents.all()).filter(|_| agent.is_here);
    notes.extend(shared.map(|text| note(text.into(), palette.content_secondary)));
    let setup = agent.setup(agents.all());
    if agent.is_here && agent.id == "codex" && setup == Setup::Done {
        let text = "Codex asks once for the hook: type /hooks in it.";
        notes.push(note(text.into(), palette.content_secondary));
    }
    let has_some = !notes.is_empty();
    has_some.then(|| div().flex().flex_col().gap(px(2.)).children(notes))
}

/// The question before Rex leaves an agent: a title and a text.
pub fn removal(id: &str, cx: &App) -> (String, String) {
    let agents = shared(cx).read(cx).all();
    let text = agents.iter().find(|agent| agent.id == id);
    let text = text.map(|agent| removal_words(agent, agents));
    let title = format!("Remove Rex from {}?", name(id));
    (title, text.unwrap_or_default())
}

fn removal_words(agent: &Agent, all: &[Agent]) -> String {
    let text = format!(
        "Changes {}. Only what Rex added goes away, and a copy of the files is kept.",
        files(&[agent])
    );
    let sharers = agent.sharers(all);
    let verb = match sharers[..] {
        [] => return text,
        [_] => "loses",
        _ => "lose",
    };
    let names = names(&sharers);
    format!("{text} {names} {verb} the skill too, until you set it up again.")
}

/// `None` while no agent is set up.
pub fn names_row(cx: &App) -> Option<SettingRow> {
    let agents = shared(cx).read(cx);
    let set_up: Vec<_> = agents.set_up().collect();
    let mut choices = set_up.iter().filter_map(|agent| agent.names_sessions);
    let on = choices.next()? && choices.all(|names| names);
    let about = format!("After the task they work on. Changes {}.", files(&set_up));
    let control = switch("name-sessions", on)
        .name("Agents name sessions")
        .disabled(agents.is_changing())
        .on_change(|on, _, cx| {
            let agents = shared(cx).clone();
            agents.update(cx, |agents, cx| agents.name_sessions(on, cx));
        });
    let row = setting_row("Agents name sessions")
        .about(about)
        .control(control);
    Some(row)
}

pub fn change(change: Change, agents: Vec<String>, cx: &mut App) {
    let shared = shared(cx).clone();
    shared.update(cx, |all, cx| all.change(change, agents, cx));
}

#[cfg(test)]
mod tests {
    use super::super::skill::{Item, ItemState};
    use super::*;

    #[test]
    fn who_shares_the_skill_is_told() {
        use ItemState::{Current, Missing};
        let agent = |id: &str, items: &[(&str, ItemState)]| {
            let items = items.iter().map(|(path, state)| Item {
                path: Some(path.into()),
                state: *state,
                error: None,
            });
            Agent {
                id: id.to_owned(),
                is_here: true,
                names_sessions: None,
                items: items.collect(),
            }
        };
        let all = [
            agent("claude", &[("/claude", Current)]),
            agent("codex", &[("/shared", Current), ("/hooks", Missing)]),
            agent("pi", &[("/shared", Current)]),
        ];
        let words = |index: usize| shared_words(&all[index], &all).unwrap_or_default();
        assert_eq!(words(0), "");
        assert!(words(1).ends_with("shares with Pi, but has no hook."));
        assert_eq!(words(2), "It shares the skill with Codex.");
        assert!(removal_words(&all[2], &all).contains("Codex loses the skill too"));
        assert!(!removal_words(&all[0], &all).contains("too"));
    }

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
