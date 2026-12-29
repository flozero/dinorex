//! Which server each host is. A host keeps the one it had when the user added it. When another one
//! answers, or one that is another host already, nothing goes to it before the user says so.
//!
//! The client does the waiting: see `Options::expects`. Here is what the app knows of the hosts.

use super::{Host, HostId, HostStatus, Hosts};
use crate::core::Core;
use gpui::{App, Context, Entity};
use rex_client::{Address, ConnectionState, Error};

/// A server that waits for the word of the user.
#[derive(Clone, Debug, PartialEq)]
pub struct Doubt {
    /// Which server it says it is.
    pub(super) claimed: String,
    /// The host of the list that is this server too.
    pub twin: Option<String>,
    /// It is not the one that this host was until now.
    pub is_new: bool,
    /// The host that has terminals on this server, as it says. They go straight there once the user
    /// agrees. It is asked last, when the rest is sure.
    pub named_by: Option<String>,
    /// The host is connected, and stays so whatever the answer is.
    pub is_connected: bool,
}

/// The server that answers in place of the one that the client expects.
fn stranger(core: &Core) -> Option<&str> {
    match &core.state().connection {
        ConnectionState::Failed(Error::OtherServer { host_id }) => Some(host_id),
        _ => None,
    }
}

/// The server and its run, while it is connected.
fn run_of(host: &Host, cx: &App) -> Option<(String, String)> {
    let state = host.core.as_ref()?.read(cx).state();
    let server = state.server.as_ref().filter(|_| state.is_connected())?;
    Some((server.host_id.clone()?, server.instance_id.clone()))
}

/// Whether this host has blocks on the server of this id, as it says. Its own do not count.
fn names(host: &Host, host_id: &str, cx: &App) -> bool {
    let Some(state) = host.core.as_ref().map(|core| core.read(cx).state()) else {
        return false;
    };
    let own = state
        .server
        .as_ref()
        .and_then(|server| server.host_id.as_deref());
    let mut blocks = state.sessions.iter().flat_map(|session| session.blocks());
    own != Some(host_id) && blocks.any(|block| block.host_id.as_deref() == Some(host_id))
}

impl Hosts {
    /// `None` when there is nothing to ask: it is the first time, or it is the known one, and no
    /// other host has something there.
    fn doubt(&self, host: &Host, claimed: &str, cx: &App) -> Option<Doubt> {
        let saved = host.saved.as_ref()?;
        let is_known = saved.host_id == claimed;
        if is_known && (saved.vouched.is_some() || claimed.is_empty()) {
            return None;
        }
        let is_twin = |other: &&Host| {
            let id = match &other.saved {
                Some(saved) => &saved.host_id,
                None => &self.file.this_computer,
            };
            !is_known && other.id != host.id && !claimed.is_empty() && id == claimed
        };
        let twin = self.list.iter().find(is_twin);
        let is_new = !is_known && !saved.host_id.is_empty();
        let is_sure = !is_new && twin.is_none();
        let mut others = self.list.iter().filter(|other| other.id != host.id);
        let named_by = others.find(|other| is_sure && names(other, claimed, cx));
        (!is_sure || named_by.is_some()).then(|| Doubt {
            claimed: claimed.to_owned(),
            is_new,
            twin: twin.map(|twin| twin.name().into()),
            named_by: named_by.map(|other| other.name().into()),
            is_connected: is_known,
        })
    }

    /// How this host is doing, with what only the list can tell.
    pub(super) fn status_with(&self, host: &Host, core: &Entity<Core>, cx: &App) -> HostStatus {
        let core = core.read(cx);
        let stranger = stranger(core);
        let server = core.state().server.as_ref();
        let server = server.filter(|_| core.state().is_connected());
        let claimed = stranger.or_else(|| server?.host_id.as_deref());
        if let Some(doubt) = claimed.and_then(|claimed| self.doubt(host, claimed, cx)) {
            return HostStatus::Doubt(doubt);
        }
        match stranger {
            Some(_) => HostStatus::Connecting,
            None => HostStatus::of(core),
        }
    }

    /// The user agrees that this is the server of the host.
    pub fn accept(&mut self, id: &HostId, doubt: &Doubt, cx: &mut Context<Self>) {
        let vouched = doubt.named_by.as_ref().map(|_| true);
        self.answer(id, doubt, vouched, cx);
    }

    /// The host can be used, but the terminals of the other one keep going through it.
    pub fn go_around(&mut self, id: &HostId, doubt: &Doubt, cx: &mut Context<Self>) {
        self.answer(id, doubt, Some(false), cx);
    }

    fn answer(
        &mut self,
        id: &HostId,
        doubt: &Doubt,
        vouched: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        self.want(id);
        if let Some(index) = self.position(id) {
            self.know(index, doubt.claimed.clone(), vouched, cx);
        }
    }

    fn know(
        &mut self,
        index: usize,
        host_id: String,
        vouched: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        let host = &mut self.list[index];
        if let (Some(saved), Some(core)) = (&mut host.saved, &host.core) {
            saved.host_id.clone_from(&host_id);
            saved.vouched = vouched;
            let rex = core.read(cx).rex();
            rex.vouch(vouched == Some(true));
            rex.expect(host_id);
            self.save(cx);
        }
    }

    /// Keeps what the servers say of themselves, when nothing is against it.
    pub(super) fn learn(&mut self, cx: &mut Context<Self>) {
        let here = self.list[0].core.as_ref().map(|core| core.read(cx));
        let here = here.filter(|core| core.is_same_computer());
        let server = here.and_then(|core| core.state().server.clone());
        if let Some(id) = server.and_then(|server| server.host_id.clone())
            && self.file.this_computer != id
        {
            self.file.this_computer = id;
            if self.list.len() > 1 {
                self.save(cx);
            }
        }
        for index in 1..self.list.len() {
            let host = &self.list[index];
            let (Some(saved), Some(core)) = (&host.saved, &host.core) else {
                continue;
            };
            let core = core.read(cx);
            let address = Address::read(&saved.address).ok();
            let address = address.filter(|_| core.rex().has_https());
            let address = address.and_then(|address| address.with_https());
            let claimed = stranger(core).filter(|claimed| saved.host_id != *claimed);
            let claimed = claimed.map(str::to_owned);
            let claimed = claimed.filter(|claimed| self.doubt(host, claimed, cx).is_none());
            if let Some(claimed) = claimed {
                self.know(index, claimed, None, cx);
            }
            if let (Some(address), Some(saved)) = (address, &mut self.list[index].saved) {
                saved.address = address.to_string();
                self.save(cx);
            }
        }
    }

    /// Two addresses can lead to one server: it is connected once, unless windows use both. The
    /// one in use stays, else the first of the list.
    pub(super) fn part_from_twins(&mut self, cx: &mut Context<Self>) {
        self.free_twins(cx);
        let runs: Vec<_> = self.list.iter().map(|host| run_of(host, cx)).collect();
        let twin_of = |index: usize| {
            let run = runs[index].as_ref()?;
            let mut others = runs.iter().enumerate();
            let twin =
                others.position(|(other, its)| other != index && its.as_ref() == Some(run))?;
            Some((index, twin))
        };
        let is_idle =
            |(index, _): &(usize, usize)| !crate::windows::use_host(&self.list[*index].id, cx);
        let twins = (1..runs.len()).rev().filter_map(twin_of);
        let Some((index, twin)) = twins.into_iter().find(is_idle) else {
            return;
        };
        let twin = self.list[twin].id.clone();
        self.leave(index, cx);
        self.list[index].same_as = Some(twin);
    }

    /// A window opens on this host: it is connected even if another address leads to its server.
    pub(super) fn leave_twin(&mut self, id: &HostId, cx: &mut Context<Self>) {
        if let Some(index) = self.position(id)
            && self.list[index].same_as.take().is_some()
        {
            self.follow(index, cx);
        }
    }

    /// The host that these waited for is gone, or does not answer any more.
    pub(super) fn free_twins(&mut self, cx: &mut Context<Self>) {
        let is_up = |id: &HostId| {
            let host = self.list.iter().find(|host| host.id == *id);
            let core = host.and_then(|host| host.core.as_ref());
            core.is_some_and(|core| !core.read(cx).is_down())
        };
        let free = |host: &Host| host.same_as.as_ref().is_some_and(|id| !is_up(id));
        let freed: Vec<_> = (0..self.list.len())
            .filter(|index| free(&self.list[*index]))
            .collect();
        for index in freed {
            self.list[index].same_as = None;
            self.follow(index, cx);
        }
    }
}
