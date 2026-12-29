//! Rex for the coding agents of this computer: a skill that teaches them the `rex` command, and a
//! hook that tells them where they run.
//!
//! The files belong to other programs. Nothing changes without a click on that agent, the page
//! says before which files change, and a copy of them is made first.
//!
//! - `skill.rs`: the command `rex skill`, that does the work.
//! - `keep.rs`: the copies.
//! - `view.rs`: the rows of the settings and of the onboarding.

mod keep;
mod skill;
mod view;

pub use skill::{Change, Tool};
pub use view::{AskToRemove, change, list, names_row, removal};

use gpui::{App, AppContext, Context, Entity, Global, SharedString};
use skill::{Agent, ItemState};
use std::path::PathBuf;

/// How much of Rex an agent has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setup {
    None,
    /// A part is missing, or is of an older Rex.
    Old,
    Done,
    /// A file cannot be read. It is not touched.
    Broken,
}

impl Agent {
    pub fn setup(&self) -> Setup {
        // Another skill with the same name stays, and the rest can be there or not.
        let ours = self.items.iter().map(|item| item.state);
        let ours = ours.filter(|it| !matches!(it, ItemState::Unsupported | ItemState::Foreign));
        let states: Vec<_> = ours.collect();
        let all = |state| states.iter().all(|it| *it == state);
        if states.contains(&ItemState::Unreadable) {
            Setup::Broken
        } else if all(ItemState::Missing) {
            Setup::None
        } else if all(ItemState::Current) {
            Setup::Done
        } else {
            Setup::Old
        }
    }

    /// The files that a change is about, each one once.
    pub fn paths(&self) -> Vec<PathBuf> {
        let mut paths: Vec<PathBuf> = Vec::new();
        for path in self.items.iter().filter_map(|item| item.path.as_ref()) {
            if !paths.contains(path) {
                paths.push(path.clone());
            }
        }
        paths
    }

    fn has_foreign(&self) -> bool {
        self.items.iter().any(|it| it.state == ItemState::Foreign)
    }

    /// Whether something of Rex is there, in a file that no other agent reads.
    fn has_its_own(&self, others: &[Agent]) -> bool {
        self.items.iter().any(|item| {
            let is_there = matches!(item.state, ItemState::Current | ItemState::Outdated);
            let others = others.iter().filter(|other| other.id != self.id);
            let mut items = others.flat_map(|other| &other.items);
            is_there && items.all(|other| other.path != item.path)
        })
    }
}

pub struct Agents {
    tool: Tool,
    /// For the copies of the files. `None` in tests that change nothing.
    kept: Option<PathBuf>,
    /// `None` until the command has answered.
    all: Option<Vec<Agent>>,
    /// Why the command does not answer.
    failure: Option<SharedString>,
    /// Why the last change was not complete, by agent.
    problem: Option<(String, SharedString)>,
    /// The agents that are changing. One change at a time: they share files.
    changing: Vec<String>,
    is_asking: bool,
}

struct Shared(Entity<Agents>);

impl Global for Shared {}

/// `kept`: the folder for the copies of the files.
pub fn init(tool: Tool, kept: Option<PathBuf>, cx: &mut App) {
    let agents = cx.new(|_| Agents {
        tool,
        kept,
        all: None,
        failure: None,
        problem: None,
        changing: Vec::new(),
        is_asking: false,
    });
    cx.set_global(Shared(agents));
}

pub fn shared(cx: &App) -> &Entity<Agents> {
    &cx.global::<Shared>().0
}

impl Agents {
    pub fn all(&self) -> &[Agent] {
        self.all.as_deref().unwrap_or_default()
    }

    pub fn is_changing(&self) -> bool {
        !self.changing.is_empty()
    }

    /// The agents of this computer that have Rex, by id.
    pub fn set_up(&self) -> Vec<String> {
        let ready = self
            .all()
            .iter()
            .filter(|agent| agent.is_here && matches!(agent.setup(), Setup::Done | Setup::Old));
        ready.map(|agent| agent.id.clone()).collect()
    }

    /// Looks at the files again. Another program can have changed them.
    pub fn look(&mut self, cx: &mut Context<Self>) {
        if self.is_asking || self.is_changing() {
            return;
        }
        self.is_asking = true;
        let tool = self.tool.clone();
        let agents = cx.background_spawn(async move { tool.agents() });
        cx.spawn(async move |this, cx| {
            let agents = agents.await;
            let _ = this.update(cx, |this, cx| {
                this.is_asking = false;
                this.show(agents, cx);
            });
        })
        .detach();
    }

    fn show(&mut self, agents: Result<Vec<Agent>, String>, cx: &mut Context<Self>) {
        match agents {
            Ok(agents) => (self.all, self.failure) = (Some(agents), None),
            Err(error) => self.failure = Some(error.into()),
        }
        cx.notify();
    }

    /// Only for a click of the user on these agents.
    pub fn change(&mut self, change: Change, ids: Vec<String>, cx: &mut Context<Self>) {
        let Some(first) = ids.first().cloned() else {
            return;
        };
        if self.is_changing() {
            return;
        }
        let about = self.all().iter().filter(|agent| ids.contains(&agent.id));
        let paths: Vec<_> = about.flat_map(Agent::paths).collect();
        let (tool, kept) = (self.tool.clone(), self.kept.clone());
        self.changing = ids.clone();
        self.problem = None;
        let work = cx.background_spawn(async move {
            let done = match kept.map(|kept| keep::keep(&paths, &kept)) {
                Some(Err(error)) => Err(format!(
                    "Nothing has changed: a copy of the files cannot be made ({error})."
                )),
                _ => tool.change(change, &ids),
            };
            (done, tool.agents())
        });
        cx.spawn(async move |this, cx| {
            let (done, agents) = work.await;
            let _ = this.update(cx, |this, cx| {
                this.changing.clear();
                this.problem = done.err().map(|error| (first, error.into()));
                this.show(agents, cx);
            });
        })
        .detach();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skill::Item;

    fn agent(id: &str, items: &[(&str, ItemState)]) -> Agent {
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
    }

    #[test]
    fn a_setup_is_read_from_all_the_files() {
        use ItemState::*;
        let setup = |states: &[ItemState]| {
            let items: Vec<_> = states.iter().map(|state| ("/a", *state)).collect();
            agent("claude", &items).setup()
        };
        assert_eq!(setup(&[Missing, Missing]), Setup::None);
        assert_eq!(setup(&[Current, Unsupported]), Setup::Done);
        assert_eq!(setup(&[Current, Missing]), Setup::Old);
        assert_eq!(setup(&[Current, Outdated]), Setup::Old);
        assert_eq!(setup(&[Foreign, Current]), Setup::Done);
        assert_eq!(setup(&[Foreign, Missing]), Setup::None);
        assert_eq!(setup(&[Current, Unreadable]), Setup::Broken);
    }

    #[test]
    fn a_shared_file_belongs_to_nobody() {
        use ItemState::*;
        let codex = agent("codex", &[("/shared", Current), ("/hooks", Current)]);
        let pi = agent("pi", &[("/shared", Current)]);
        let all = [codex.clone(), pi.clone()];
        assert!(codex.has_its_own(&all));
        assert!(!pi.has_its_own(&all));
        assert!(pi.has_its_own(std::slice::from_ref(&pi)));
    }

    #[test]
    fn a_file_with_two_hooks_is_named_once() {
        let state = ItemState::Missing;
        let claude = agent(
            "claude",
            &[("/skill", state), ("/hooks", state), ("/hooks", state)],
        );
        assert_eq!(claude.paths(), [PathBuf::from("/skill"), "/hooks".into()]);
    }
}
