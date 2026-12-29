//! Rex in the files of the coding agents, in a home folder of the test.

use super::keys::Keyboard;
use super::*;
use crate::actions::Call;
use crate::agents::{self, Agents, Change, Setup};
use std::fs;

const CLAUDE: &str = "{\n  \"model\": \"mine\"\n}\n";

impl Keyboard<'_> {
    fn agents<T>(&mut self, read: impl FnOnce(&Agents) -> T) -> T {
        let agents = self.app.cx.update(|cx| agents::shared(cx).clone());
        agents.read_with(self.app.cx, |agents, _| read(agents))
    }

    #[track_caller]
    fn wait_for_agents(&mut self, what: &str, done: impl Fn(&Agents) -> bool) {
        let end = Instant::now() + PATIENCE;
        while !self.agents(&done) {
            assert!(Instant::now() < end, "waited for {what}");
            self.app.settle();
        }
    }

    fn change_claude(&mut self, change: Change) {
        self.change_agent("claude", change);
    }

    fn change_agent(&mut self, id: &str, change: Change) {
        self.app
            .cx
            .update(|cx| agents::change(change, vec![id.to_owned()], cx));
        self.wait_for_agents("the change", |agents| !agents.is_changing());
    }
}

fn claude(agents: &Agents) -> Setup {
    let mut all = agents.all().iter();
    let claude = all.find(|agent| agent.id == "claude").expect("an answer");
    claude.setup(agents.all())
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn an_agent_changes_only_when_the_user_says_so(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let copies = test.socket().with_file_name("copies");
    let (folder, kept) = (copies.join("home/.claude"), copies.join("kept"));
    let settings = folder.join("settings.json");
    fs::create_dir_all(&folder).unwrap();
    fs::write(&settings, CLAUDE).unwrap();

    // The action only shows the page.
    test.perform(Call::from("client.agents.setup"));
    test.wait_for_agents("the agents", |agents| !agents.all().is_empty());
    assert_eq!(test.agents(claude), Setup::None);
    assert_eq!(fs::read_to_string(&settings).unwrap(), CLAUDE);
    assert!(!folder.join("skills").exists() && !kept.exists());

    test.change_claude(Change::SetUp);
    assert_eq!(test.agents(claude), Setup::Done);
    assert!(folder.join("skills/rex/SKILL.md").exists());
    let with_rex = fs::read_to_string(&settings).unwrap();
    assert!(with_rex.contains("\"mine\"") && with_rex.contains("rex"));
    let copy = fs::read_dir(&kept).unwrap().next().unwrap().unwrap();
    let copy = fs::read_to_string(copy.path().join("1-settings.json")).unwrap();
    assert_eq!(copy, CLAUDE);

    let names = |agents: &Agents| agents.all()[0].names_sessions;
    assert_eq!(test.agents(names), Some(false));
    test.change_claude(Change::NameSessions(true));
    assert_eq!(test.agents(names), Some(true));

    test.change_claude(Change::Remove);
    assert_eq!(test.agents(claude), Setup::None);
    assert!(!folder.join("skills/rex").exists());
    let without: serde_json::Value = serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
    assert_eq!(without["model"], "mine");

    // A file with a mistake stays as it is.
    fs::write(&settings, "{mine").unwrap();
    test.change_claude(Change::SetUp);
    assert_eq!(fs::read_to_string(&settings).unwrap(), "{mine");
    assert_eq!(test.agents(claude), Setup::Broken);
}

/// Codex, OpenCode and Pi read the same skill.
#[gpui::test]
#[ignore = "needs the rex command"]
fn naming_sessions_leaves_the_agents_that_nobody_chose(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    let home = test.socket().with_file_name("copies").join("home");
    for folder in [".codex", ".pi"] {
        fs::create_dir_all(home.join(folder)).unwrap();
    }
    test.perform(Call::from("client.agents.setup"));
    test.wait_for_agents("the agents", |agents| !agents.all().is_empty());
    test.change_agent("pi", Change::SetUp);
    let codex = |agents: &Agents| {
        let codex = agents.all().iter().find(|agent| agent.id == "codex");
        codex.unwrap().setup(agents.all())
    };
    assert_eq!(test.agents(codex), Setup::OnlyShared);

    test.app.cx.update(|cx| {
        let agents = agents::shared(cx).clone();
        agents.update(cx, |agents, cx| agents.name_sessions(true, cx));
    });
    test.wait_for_agents("the change", |agents| {
        let mut all = agents.all().iter();
        all.any(|agent| agent.id == "pi" && agent.names_sessions == Some(true))
    });
    assert!(!home.join(".codex/hooks.json").exists());
}
