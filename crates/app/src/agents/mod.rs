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

use crate::windows;
use futures::future::{Either, select};
use gpui::{App, AppContext, Context, Entity, Global, SharedString};
use serde_json::json;
use skill::{Agent, Item, ItemState};
use std::path::PathBuf;
use std::time::Duration;

/// The agents do not wait longer for a server that is stuck.
const LIMIT_OF_SERVER: Duration = Duration::from_secs(2);

/// How much of Rex an agent has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setup {
    None,
    /// It reads the skill of other agents, but its own files have nothing of Rex.
    OnlyShared,
    /// A part is not there.
    Partial,
    /// A part is of an older Rex.
    Old,
    Done,
    /// A file cannot be read. It is not touched.
    Broken,
}

impl Setup {
    /// Whether the user has set it up, as far as the files tell.
    pub fn is_chosen(self) -> bool {
        matches!(self, Self::Partial | Self::Old | Self::Done)
    }
}

impl Agent {
    /// `all`: some agents read the same skill, so what is there can be there for another one.
    pub fn setup(&self, all: &[Agent]) -> Setup {
        // Another skill with the same name stays, and the rest can be there or not.
        let known = |it: &&Item| !matches!(it.state, ItemState::Unsupported | ItemState::Foreign);
        let items: Vec<_> = self.items.iter().filter(known).collect();
        let every = |state| items.iter().all(|it| it.state == state);
        let mut own = items.iter().filter(|it| !self.shares(it, all)).peekable();
        let has_own_files = own.peek().is_some();
        if items.iter().any(|it| it.state == ItemState::Unreadable) {
            Setup::Broken
        } else if every(ItemState::Missing) {
            Setup::None
        } else if has_own_files && own.all(|it| it.state == ItemState::Missing) {
            Setup::OnlyShared
        } else if items.iter().any(|it| it.state == ItemState::Missing) {
            Setup::Partial
        } else if every(ItemState::Current) {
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

    /// Whether another agent has this file too.
    fn shares(&self, item: &Item, all: &[Agent]) -> bool {
        let others = all.iter().filter(|other| other.id != self.id);
        let mut items = others.flat_map(|other| &other.items);
        item.path.is_some() && items.any(|other| other.path == item.path)
    }

    /// Whether something of Rex is there, in a file that no other agent reads.
    fn has_its_own(&self, all: &[Agent]) -> bool {
        let mut items = self.items.iter();
        items.any(|item| item.state.is_there() && !self.shares(item, all))
    }

    /// The other agents of this computer that read the same skill, when it is there.
    fn sharers<'a>(&self, all: &'a [Agent]) -> Vec<&'a Agent> {
        let there = self.items.iter().filter(|item| item.state.is_there());
        let paths: Vec<_> = there.map(|item| &item.path).collect();
        let others = all.iter().filter(|other| {
            let shares = other.items.iter().any(|item| paths.contains(&&item.path));
            other.id != self.id && other.is_here && shares
        });
        others.collect()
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

    /// The agents of this computer that the user has set up.
    pub fn set_up(&self) -> impl Iterator<Item = &Agent> {
        let all = self.all().iter();
        all.filter(|agent| agent.is_here && agent.setup(self.all()).is_chosen())
    }

    /// Looks at the files again. Another program can have changed them.
    pub fn look(&mut self, cx: &mut Context<Self>) {
        if self.is_asking || self.is_changing() {
            return;
        }
        self.is_asking = true;
        let mut tool = self.tool.clone();
        let server = self.server(cx);
        let look = cx.background_spawn(async move {
            if let Some(server) = server.await {
                tool.follow(server);
            }
            (tool.agents(), tool)
        });
        cx.spawn(async move |this, cx| {
            let (agents, tool) = look.await;
            let _ = this.update(cx, |this, cx| {
                this.is_asking = false;
                // A change is then about the files that are on screen.
                this.tool = tool;
                this.show(agents, cx);
            });
        })
        .detach();
    }

    /// The process of the server, when it is on this computer.
    fn server(&self, cx: &App) -> impl Future<Output = Option<u32>> + use<> {
        let core = windows::core(cx).read(cx);
        let is_here = core.is_same_computer() && core.state().is_connected();
        let status = (is_here && self.tool.home.is_none())
            .then(|| core.rex().call("server.status", json!({})));
        let limit = cx.background_executor().timer(LIMIT_OF_SERVER);
        async move {
            match select(Box::pin(status?), limit).await {
                Either::Left((status, _)) => status.ok()?["pid"].as_u64()?.try_into().ok(),
                Either::Right(_) => None,
            }
        }
    }

    fn show(&mut self, agents: Result<Vec<Agent>, String>, cx: &mut Context<Self>) {
        match agents {
            Ok(agents) => (self.all, self.failure) = (Some(agents), None),
            Err(error) => self.failure = Some(error.into()),
        }
        cx.notify();
    }

    /// Only the agents that the user has set up change.
    pub fn name_sessions(&mut self, on: bool, cx: &mut Context<Self>) {
        let ids = self.set_up().map(|agent| agent.id.clone()).collect();
        self.change(Change::NameSessions(on), ids, cx);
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
    use ItemState::*;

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
        let setup = |states: &[ItemState]| {
            let items: Vec<_> = states.iter().map(|state| ("/a", *state)).collect();
            agent("claude", &items).setup(&[])
        };
        assert_eq!(setup(&[Missing, Missing]), Setup::None);
        assert_eq!(setup(&[Current, Unsupported]), Setup::Done);
        assert_eq!(setup(&[Current, Missing]), Setup::Partial);
        assert_eq!(setup(&[Current, Outdated]), Setup::Old);
        assert_eq!(setup(&[Foreign, Current]), Setup::Done);
        assert_eq!(setup(&[Foreign, Missing]), Setup::None);
        assert_eq!(setup(&[Current, Unreadable]), Setup::Broken);
    }

    #[test]
    fn the_skill_of_another_agent_is_no_choice() {
        let codex = |hook| agent("codex", &[("/shared", Current), ("/codex", hook)]);
        let agy = agent("agy", &[("/shared", Current), ("/agy", Missing)]);
        let pi = agent("pi", &[("/shared", Current)]);
        let all = [codex(Current), agy.clone(), pi.clone()];
        assert_eq!(all[0].setup(&all), Setup::Done);
        assert_eq!(agy.setup(&all), Setup::OnlyShared);
        // It has no other file: nothing is missing.
        assert_eq!(pi.setup(&all), Setup::Done);

        assert!(all[0].has_its_own(&all));
        assert!(!pi.has_its_own(&all));
        assert!(pi.has_its_own(std::slice::from_ref(&pi)));

        let names = |agents: Vec<&Agent>| agents.iter().map(|it| it.id.clone()).collect::<Vec<_>>();
        assert_eq!(names(pi.sharers(&all)), ["codex", "agy"]);
        // Another agent took the skill away with it.
        let codex = agent("codex", &[("/shared", Missing), ("/codex", Current)]);
        let pi = agent("pi", &[("/shared", Missing)]);
        let all = [codex.clone(), pi];
        assert_eq!(codex.setup(&all), Setup::Partial);
        assert!(codex.sharers(&all).is_empty());
    }

    #[test]
    fn a_file_with_two_hooks_is_named_once() {
        let items = [
            ("/skill", Missing),
            ("/hooks", Missing),
            ("/hooks", Missing),
        ];
        let claude = agent("claude", &items);
        assert_eq!(claude.paths(), [PathBuf::from("/skill"), "/hooks".into()]);
    }
}
