//! The servers of the app: the one of this computer, then the remote hosts of the user.
//!
//! - Each host that is connected has its own [`Core`], with threads of its own. So a host that is
//!   slow or dead costs nothing to the others, nor to the start.
//! - `saved.rs` has their file, `status.rs` says how each one is doing.
//! - [`shared`] is what views observe. Change the list only with the functions of [`Hosts`].
//!
//! # A remote host is not trusted
//!
//! Its ids can be the ones of another server, by accident or not. So a session, a tab or a pane is
//! always the one of a [`Core`]: never look for an id in all the hosts. What a remote server asks
//! this app to do is refused, or waits for the user: see `remote.rs`.

pub mod agent;
mod saved;
mod status;

pub use saved::{File, HostColor, LONGEST_NAME, SavedHost};
pub use status::HostStatus;

use crate::core::{Core, Marks};
use crate::failure;
use dinorex_ui::Settings;
use gpui::{App, AppContext, Context, Entity, Global, SharedString, Subscription};
use rex_client::{Address, Options, Programs};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub type HostId = SharedString;

/// The server of this computer.
pub const HERE: HostId = SharedString::new_static("here");

pub struct Host {
    pub id: HostId,
    /// `None` for this computer.
    pub saved: Option<SavedHost>,
    /// `None` when it is not connected, nor about to be.
    pub core: Option<Entity<Core>>,
    /// The host before it in the list that leads to the same server.
    same_as: Option<HostId>,
    _news: Option<Subscription>,
}

impl Host {
    pub fn is_here(&self) -> bool {
        self.id == HERE
    }

    pub fn name(&self) -> SharedString {
        match &self.saved {
            Some(saved) => saved.name().into(),
            None => "This Computer".into(),
        }
    }
}

pub struct Hosts {
    /// This computer is the first.
    list: Vec<Host>,
    file: File,
    /// What the user has seen on each host.
    marks: BTreeMap<String, Marks>,
}

struct Shared(Entity<Hosts>);

impl Global for Shared {}

/// To observe the hosts, or to change them. [`start`] must come before.
pub fn shared(cx: &App) -> &Entity<Hosts> {
    &cx.global::<Shared>().0
}

pub fn list(cx: &App) -> &[Host] {
    &shared(cx).read(cx).list
}

pub fn get<'a>(id: &HostId, cx: &'a App) -> Option<&'a Host> {
    list(cx).iter().find(|host| host.id == *id)
}

/// The server of this computer.
pub fn here(cx: &App) -> Option<&Entity<Core>> {
    list(cx).first()?.core.as_ref()
}

/// The ones to show, in the order of the user.
pub fn cores(cx: &App) -> impl Iterator<Item = &Entity<Core>> {
    list(cx).iter().filter_map(|host| host.core.as_ref())
}

/// Whether the user has more than this computer.
pub fn has_remote(cx: &App) -> bool {
    list(cx).len() > 1
}

/// Starts the client of every host that was not disconnected.
pub fn start(core: Entity<Core>, file: File, marks: BTreeMap<String, Marks>, cx: &mut App) {
    let hosts = cx.new(|cx| Hosts::new(core, file, marks, cx));
    cx.set_global(Shared(hosts.clone()));
    // Once the global is there: the first news of a host look for it.
    hosts.update(cx, |hosts, cx| {
        for index in 1..hosts.list.len() {
            hosts.follow(index, cx);
        }
    });
}

/// Asks for another attempt.
pub fn retry(id: &HostId, cx: &App) {
    if let Some(core) = get(id, cx).and_then(|host| host.core.as_ref()) {
        core.read(cx).rex().retry_now();
    }
}

pub fn status(host: &Host, cx: &App) -> HostStatus {
    if let Some(core) = &host.core {
        return HostStatus::of(core.read(cx));
    }
    let same = host.same_as.as_ref().and_then(|id| get(id, cx));
    match same {
        Some(same) => HostStatus::SameAs(same.name().into()),
        None => HostStatus::Disconnected,
    }
}

/// Why a host cannot be saved.
#[derive(Clone, Debug, PartialEq)]
pub enum Wrong {
    Address(String),
    Label(&'static str),
}

impl Hosts {
    fn new(
        core: Entity<Core>,
        mut file: File,
        marks: BTreeMap<String, Marks>,
        cx: &mut Context<Self>,
    ) -> Self {
        let news = Self::observe(&core, cx);
        let mut list = vec![Host {
            id: HERE,
            saved: None,
            core: Some(core),
            same_as: None,
            _news: Some(news),
        }];
        for saved in file.read() {
            list.push(not_connected(saved));
        }
        Self { list, file, marks }
    }

    /// The file has a mistake: nothing can be saved before the user corrects it.
    pub fn problem(&self) -> Option<&str> {
        self.file.problem.as_deref()
    }

    pub fn file(&self) -> Option<PathBuf> {
        self.file.path().map(ToOwned::to_owned)
    }

    /// For the next run.
    pub fn marks(&self, cx: &App) -> BTreeMap<String, Marks> {
        let mut marks = self.marks.clone();
        for host in self.list.iter().filter(|host| !host.is_here()) {
            if let Some(core) = &host.core {
                marks.insert(host.id.to_string(), core.read(cx).marks().clone());
            }
        }
        marks
    }

    fn position(&self, id: &HostId) -> Option<usize> {
        // This computer never changes.
        let mut remote = self.list.iter().skip(1);
        Some(remote.position(|host| host.id == *id)? + 1)
    }

    fn observe(core: &Entity<Core>, cx: &mut Context<Self>) -> Subscription {
        cx.observe(core, |this, _, cx| {
            this.part_from_doubles(cx);
            cx.notify();
        })
    }

    /// Starts the client of this host, unless the user does not want it.
    fn follow(&mut self, index: usize, cx: &mut Context<Self>) {
        let host = &self.list[index];
        let Some(saved) = host.saved.clone() else {
            return;
        };
        if saved.disconnected || host.core.is_some() || host.same_as.is_some() {
            return;
        }
        let Ok(address) = Address::read(&saved.address) else {
            return;
        };
        let options = Options {
            address,
            programs: Programs {
                ssh_agent: agent::socket(Settings::get(cx)),
                ..Programs::default()
            },
            same_computer: false,
            ..Options::default()
        };
        let marks = self.marks.get(&saved.id).cloned().unwrap_or_default();
        match Core::start_host(options, host.id.clone(), marks, cx) {
            Ok(core) => {
                let host = &mut self.list[index];
                host._news = Some(Self::observe(&core, cx));
                host.core = Some(core);
            }
            Err(error) => failure::tell(&error, cx),
        }
        cx.notify();
    }

    /// Lets go of the client. The sessions go on over there.
    fn leave(&mut self, index: usize, cx: &mut Context<Self>) {
        let host = &mut self.list[index];
        host._news = None;
        host.same_as = None;
        if let Some(core) = host.core.take() {
            let marks = core.read(cx).marks().clone();
            self.marks.insert(host.id.to_string(), marks);
            let rex = core.read(cx).rex().clone();
            // It waits for the last actions to leave.
            cx.background_spawn(async move { rex.close() }).detach();
        }
        let id = self.list[index].id.clone();
        self.free_doubles(&id, cx);
        cx.notify();
    }

    /// Two addresses can lead to one server: it is connected once, by the first of the list.
    fn part_from_doubles(&mut self, cx: &mut Context<Self>) {
        let run_of = |host: &Host| {
            let state = host.core.as_ref()?.read(cx).state();
            let server = state.server.as_ref().filter(|_| state.is_connected())?;
            Some((server.host_id.clone(), server.instance_id.clone()))
        };
        let runs: Vec<_> = self.list.iter().map(run_of).collect();
        let double = |index: usize| {
            let run = runs[index].as_ref()?;
            let first = runs[..index]
                .iter()
                .position(|other| other.as_ref() == Some(run))?;
            Some((index, first))
        };
        let Some((index, first)) = (1..runs.len()).find_map(double) else {
            return;
        };
        let first = self.list[first].id.clone();
        self.leave(index, cx);
        self.list[index].same_as = Some(first);
    }

    /// The host that these waited for is gone.
    fn free_doubles(&mut self, id: &HostId, cx: &mut Context<Self>) {
        for index in 1..self.list.len() {
            if self.list[index].same_as.as_ref() == Some(id) {
                self.list[index].same_as = None;
                self.follow(index, cx);
            }
        }
    }

    pub fn connect(&mut self, id: &HostId, cx: &mut Context<Self>) {
        self.set_disconnected(id, false, cx);
    }

    pub fn disconnect(&mut self, id: &HostId, cx: &mut Context<Self>) {
        self.set_disconnected(id, true, cx);
    }

    fn set_disconnected(&mut self, id: &HostId, disconnected: bool, cx: &mut Context<Self>) {
        let Some(index) = self.position(id) else {
            return;
        };
        if let Some(saved) = &mut self.list[index].saved {
            saved.disconnected = disconnected;
        }
        match disconnected {
            true => self.leave(index, cx),
            false => {
                self.list[index].same_as = None;
                self.follow(index, cx);
            }
        }
        self.save(cx);
    }

    /// Checks what the user wrote. `id`: the host that is changed, if it is not a new one.
    pub fn check(&self, id: Option<&HostId>, label: &str, address: &str) -> Result<(), Wrong> {
        if let Err(error) = Address::read(address) {
            let error = failure::sentence(error);
            return Err(Wrong::Address(error));
        }
        let label = label.trim();
        if label.chars().count() > LONGEST_NAME || label.chars().any(char::is_control) {
            return Err(Wrong::Label("This name is too long."));
        }
        let others = self.list.iter().filter(|host| Some(&host.id) != id);
        let is_taken = |host: &Host| host.name().to_lowercase() == label.to_lowercase();
        if !label.is_empty() && others.into_iter().any(is_taken) {
            return Err(Wrong::Label("Another host has this name."));
        }
        Ok(())
    }

    /// Adds a host at the end of the list, and connects it.
    pub fn add(
        &mut self,
        label: &str,
        address: &str,
        color: Option<HostColor>,
        cx: &mut Context<Self>,
    ) -> Result<HostId, Wrong> {
        self.check(None, label, address)?;
        let saved = SavedHost {
            id: self.new_id(),
            label: label.trim().to_owned(),
            address: address.trim().to_owned(),
            color,
            disconnected: false,
        };
        let host = not_connected(saved);
        let id = host.id.clone();
        self.list.push(host);
        self.follow(self.list.len() - 1, cx);
        self.save(cx);
        Ok(id)
    }

    /// Another address starts another connection.
    pub fn edit(
        &mut self,
        id: &HostId,
        label: &str,
        address: &str,
        color: Option<HostColor>,
        cx: &mut Context<Self>,
    ) -> Result<(), Wrong> {
        self.check(Some(id), label, address)?;
        let Some(index) = self.position(id) else {
            return Ok(());
        };
        let Some(saved) = &mut self.list[index].saved else {
            return Ok(());
        };
        let address = address.trim();
        let has_moved = saved.address != address;
        saved.label = label.trim().to_owned();
        saved.address = address.to_owned();
        saved.color = color;
        if has_moved {
            self.leave(index, cx);
            self.follow(index, cx);
        }
        self.save(cx);
        Ok(())
    }

    pub fn remove(&mut self, id: &HostId, cx: &mut Context<Self>) {
        if let Some(index) = self.position(id) {
            self.leave(index, cx);
            self.list.remove(index);
            self.marks.remove(id.as_ref());
            self.save(cx);
        }
    }

    /// `to`: its place among the remote hosts.
    pub fn move_to(&mut self, id: &HostId, to: usize, cx: &mut Context<Self>) {
        if let Some(index) = self.position(id) {
            let host = self.list.remove(index);
            let to = (to + 1).min(self.list.len());
            self.list.insert(to, host);
            self.save(cx);
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let hosts = self.list.iter().filter_map(|host| host.saved.clone());
        if let Err(why) = self.file.write(hosts.collect()) {
            failure::say(
                format!("The hosts are not saved. {}", failure::sentence(why)),
                cx,
            );
        }
        cx.notify();
    }

    fn new_id(&self) -> String {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let mut number = now.unwrap_or_default().as_millis();
        while self.list.iter().any(|host| host.id == number.to_string()) {
            number += 1;
        }
        number.to_string()
    }
}

fn not_connected(saved: SavedHost) -> Host {
    Host {
        id: saved.id.clone().into(),
        saved: Some(saved),
        core: None,
        same_as: None,
        _news: None,
    }
}
