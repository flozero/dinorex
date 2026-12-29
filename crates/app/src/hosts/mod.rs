//! The servers of the app: the one of this computer, then the remote hosts of the user.
//!
//! - Each host that is connected has its own [`Core`], with threads of its own. So a host that is
//!   slow or dead costs nothing to the others, nor to the start.
//! - `saved.rs` has their file, `status.rs` says how each one is doing.
//! - `identity.rs` knows which server each host is.
//! - `filter.rs` has the ones that the sidebar shows.
//! - `found.rs` has the ones that the `rex` command knows, to add them with a click.
//! - `order.rs` lets the user drag them.
//! - `news.rs` tells the user when a host needs him, `actions.rs` has the actions about hosts.
//! - [`shared`] is what views observe. Change the list only with the functions of [`Hosts`].
//!
//! # A remote host is not trusted
//!
//! Its ids can be the ones of another server, by accident or not. So a session, a tab or a pane is
//! always the one of a [`Core`]: never look for an id in all the hosts. What a remote server asks
//! this app to do is refused, or waits for the user: see `remote.rs`.

pub mod actions;
pub mod agent;
mod filter;
mod found;
mod identity;
pub mod network;
mod news;
pub mod order;
mod saved;
mod status;

pub use filter::HostFilter;
pub use found::{Found, found};
pub use identity::Doubt;
pub use news::open as show;
pub use saved::{File, LONGEST_NAME, Look, SavedHost};
pub use status::HostStatus;

use crate::core::{Core, Marks};
use crate::failure;
use dinorex_ui::settings::HostIcon;
use dinorex_ui::{Icon, Settings};
use gpui::{App, AppContext, Context, Entity, Global, SharedString, Subscription};
use rex_client::{Address, BlockId, Error, Options, Peers, Programs, SessionId};
use std::collections::BTreeMap;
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
    /// For the main one, that the user has not named.
    main_name: SharedString,
    /// The host that leads to the same server, and is the one that is connected.
    same_as: Option<HostId>,
    /// The user has just asked for it: what it needs is asked at once.
    is_wanted: bool,
    _news: Option<Subscription>,
}

impl Host {
    pub fn is_here(&self) -> bool {
        self.id == HERE
    }

    pub fn name(&self) -> SharedString {
        match &self.saved {
            Some(saved) => saved.name().into(),
            None => self.main_name.clone(),
        }
    }

    pub fn icon(&self) -> Icon {
        match &self.saved {
            Some(saved) => drawing(saved.icon()),
            None => Icon::Laptop,
        }
    }
}

pub fn drawing(icon: HostIcon) -> Icon {
    match icon {
        HostIcon::Server => Icon::Server,
        HostIcon::Laptop => Icon::Laptop,
        HostIcon::Desktop => Icon::Screen,
        HostIcon::Tower => Icon::Tower,
        HostIcon::SmallBox => Icon::SmallBox,
        HostIcon::Cloud => Icon::Cloud,
        HostIcon::Globe => Icon::Globe,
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

#[derive(Default)]
struct Clients(Peers);

impl Global for Clients {}

/// What lets a client use the way of another one.
pub fn peers(cx: &mut App) -> Peers {
    cx.default_global::<Clients>().0.clone()
}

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
    news::start(&hosts, cx);
}

/// Reads a [`Core::unique`]: the host, and the id that it gave.
pub fn split(key: &str) -> (HostId, &str) {
    match key.split_once('/') {
        Some((host, id)) => (host.to_owned().into(), id),
        None => (HERE, key),
    }
}

pub fn name_of(id: &HostId, cx: &App) -> SharedString {
    get(id, cx).map(Host::name).unwrap_or_default()
}

/// Where the programs of this block run, when that is another computer. The window does not say it:
/// a session of this computer can have panes on others.
pub fn elsewhere(
    core: &Core,
    session: &SessionId,
    block: &BlockId,
    cx: &App,
) -> Option<SharedString> {
    if !core.is_same_computer() {
        return Some(name_of(core.host(), cx));
    }
    if core.rex().shares_files_with(session, block) {
        return None;
    }
    let state = core.state();
    let found = state.session(session);
    let host_id = found.and_then(|session| session.block(block)?.host_id.as_ref());
    // Others can claim its id.
    let is_it = |saved: &SavedHost| saved.vouched == Some(true) && Some(&saved.host_id) == host_id;
    let mut hosts = list(cx).iter();
    let host = hosts.find(|host| host.saved.as_ref().is_some_and(is_it));
    Some(host.map_or("another computer".into(), Host::name))
}

/// The name of a host, when there is more than one to tell apart.
pub fn name_among_others(id: &HostId, cx: &App) -> Option<SharedString> {
    has_remote(cx).then(|| name_of(id, cx))
}

/// The host that a script or a user names: by its id, else by its name.
pub fn named<'a>(text: &str, cx: &'a App) -> Option<&'a Host> {
    let is_named = |host: &&Host| host.name().to_lowercase() == text.to_lowercase();
    get(&text.to_owned().into(), cx).or_else(|| list(cx).iter().find(is_named))
}

pub fn status(host: &Host, cx: &App) -> HostStatus {
    if let Some(core) = &host.core {
        return shared(cx).read(cx).status_with(host, core, cx);
    }
    if let Some(same) = host.same_as.as_ref().and_then(|id| get(id, cx)) {
        return HostStatus::SameAs(same.name().into());
    }
    let wanted = host.saved.as_ref().filter(|saved| !saved.disconnected);
    match wanted.and_then(|saved| Address::read(&saved.address).err()) {
        Some(wrong) => HostStatus::Failed(Error::Unable(format!(
            "this address cannot be used: {wrong}"
        ))),
        None => HostStatus::Disconnected,
    }
}

/// The same for the host of a window. `None`: the user has removed it.
pub fn status_of(core: &Core, cx: &App) -> Option<HostStatus> {
    get(core.host(), cx).map(|host| status(host, cx))
}

/// The client of this host. One that is not connected has a client that never connects: it stands
/// for the host in a window. `None`: there is no such host.
pub fn core_to_show(id: &HostId, cx: &mut App) -> Option<Entity<Core>> {
    let hosts = shared(cx).clone();
    hosts.update(cx, |hosts, cx| hosts.leave_twin(id, cx));
    let host = get(id, cx)?;
    if let Some(core) = &host.core {
        return Some(core.clone());
    }
    let address = host.saved.as_ref()?.address.clone();
    let options = Options {
        same_computer: false,
        connects: false,
        ..options(&address, cx).unwrap_or_default()
    };
    let core = Core::start_host(options, id.clone(), Marks::default(), cx);
    core.inspect_err(|error| failure::tell(error, cx)).ok()
}

/// Why a host cannot be saved.
#[derive(Clone, Debug, PartialEq)]
pub enum Wrong {
    Address(String),
    Label(String),
}

impl Hosts {
    fn new(
        core: Entity<Core>,
        mut file: File,
        marks: BTreeMap<String, Marks>,
        cx: &mut Context<Self>,
    ) -> Self {
        let news = Self::observe(&core, cx);
        let main_name = match core.read(cx).is_same_computer() {
            true => "This Computer".into(),
            // The app was started for the server of another one.
            false => core.read(cx).address().name().into(),
        };
        let mut list = vec![Host {
            id: HERE,
            saved: None,
            main_name,
            core: Some(core),
            same_as: None,
            is_wanted: false,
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
            this.learn(cx);
            this.part_from_twins(cx);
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
        let Some(options) = options(&saved.address, cx) else {
            // Its status says why.
            return;
        };
        let options = Options {
            expects: Some(saved.host_id.clone()),
            vouched: saved.vouched == Some(true),
            ..options
        };
        let marks = self.marks.get(&saved.id).cloned().unwrap_or_default();
        match Core::start_host(options, host.id.clone(), marks, cx) {
            Ok(core) => {
                crate::remote::start_far(&core, cx);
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
            close_client(&core, cx);
        }
        self.free_twins(cx);
        cx.notify();
    }

    pub fn connect(&mut self, id: &HostId, cx: &mut Context<Self>) {
        self.set_disconnected(id, false, cx);
        self.want(id);
        self.show_without_client(id, cx);
    }

    /// Nothing more will come from a host whose address cannot be used: its page says so now.
    fn show_without_client(&self, id: &HostId, cx: &mut Context<Self>) {
        let mut hosts = self.list.iter();
        if hosts.any(|host| host.id == *id && host.core.is_none()) {
            news::open(id, cx);
        }
    }

    /// Asks for another attempt.
    pub fn retry(&mut self, id: &HostId, cx: &mut Context<Self>) {
        self.want(id);
        let host = self.list.iter().find(|host| host.id == *id);
        if let Some(core) = host.and_then(|host| host.core.as_ref()) {
            core.read(cx).rex().retry_now();
        }
        self.show_without_client(id, cx);
        cx.notify();
    }

    fn want(&mut self, id: &HostId) {
        if let Some(host) = self.list.iter_mut().find(|host| host.id == *id) {
            host.is_wanted = true;
        }
    }

    /// Whether the user waits for this host. True only once.
    fn take_wanted(&mut self, id: &HostId) -> bool {
        let host = self.list.iter_mut().find(|host| host.id == *id);
        host.is_some_and(|host| std::mem::take(&mut host.is_wanted))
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
            return Err(Wrong::Label("This name is too long.".into()));
        }
        let others = self.list.iter().filter(|host| Some(&host.id) != id);
        let is_taken = |host: &Host| host.name().to_lowercase() == label.to_lowercase();
        if !label.is_empty() && others.into_iter().any(is_taken) {
            return Err(Wrong::Label("Another host has this name.".into()));
        }
        Ok(())
    }

    /// Adds a host at the end of the list, and connects it.
    pub fn add(
        &mut self,
        label: &str,
        address: &str,
        look: Look,
        cx: &mut Context<Self>,
    ) -> Result<HostId, Wrong> {
        self.check(None, label, address)?;
        let saved = SavedHost {
            id: self.new_id(),
            label: label.trim().to_owned(),
            address: address.trim().to_owned(),
            host_id: String::new(),
            vouched: None,
            color: look.color.to_owned(),
            icon: look.icon.to_owned(),
            disconnected: false,
        };
        let host = not_connected(saved);
        let id = host.id.clone();
        self.list.push(host);
        self.want(&id);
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
        look: Look,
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
        saved.color = look.color.to_owned();
        saved.icon = look.icon.to_owned();
        if has_moved {
            saved.vouched = None;
            self.want(id);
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

/// `None` when it is not an address.
fn options(address: &str, cx: &App) -> Option<Options> {
    Some(Options {
        address: Address::read(address).ok()?,
        programs: Programs {
            ssh_agent: agent::socket(Settings::get(cx)),
            ..Programs::default()
        },
        same_computer: false,
        ..Options::default()
    })
}

/// A client that no window shows, to see if this address works.
pub fn try_address(address: &str, cx: &mut App) -> Option<Entity<Core>> {
    let options = Options {
        // It ends once the server has said which one it is.
        expects: Some(String::new()),
        ..options(address, cx)?
    };
    let core = Core::start_host(options, "test".into(), Marks::default(), cx);
    core.inspect_err(|error| failure::tell(error, cx)).ok()
}

pub fn close_client(core: &Entity<Core>, cx: &App) {
    let rex = core.read(cx).rex().clone();
    // It waits for the last actions to leave.
    cx.background_spawn(async move { rex.close() }).detach();
}

fn not_connected(saved: SavedHost) -> Host {
    Host {
        id: saved.id.clone().into(),
        saved: Some(saved),
        main_name: SharedString::default(),
        core: None,
        same_as: None,
        is_wanted: false,
        _news: None,
    }
}
