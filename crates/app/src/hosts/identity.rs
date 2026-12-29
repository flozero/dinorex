//! Which server each host is. A host keeps the one it had when the user added it. When another one
//! answers, or one that is another host already, nothing goes to it before the user says so.
//!
//! The client does the waiting: see `Options::expects`. Here is what the app knows of the hosts.

use super::{Host, HostId, HostStatus, Hosts};
use crate::core::Core;
use gpui::{App, Context, Entity};
use rex_client::{ConnectionState, Error};

/// A server that waits for the word of the user.
#[derive(Clone, Debug, PartialEq)]
pub struct Doubt {
    /// Which server it says it is.
    pub(super) claimed: String,
    /// The host of the list that is this server too. `None`: it is only not the one of before.
    pub twin: Option<String>,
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

impl Hosts {
    /// `None` when there is nothing to ask: it is the first time, or it is the known one.
    fn doubt(&self, host: &Host, claimed: &str) -> Option<Doubt> {
        let known = &host.saved.as_ref()?.host_id;
        if known == claimed {
            return None;
        }
        let is_twin = |other: &&Host| {
            let id = match &other.saved {
                Some(saved) => &saved.host_id,
                None => &self.file.this_computer,
            };
            other.id != host.id && !claimed.is_empty() && id == claimed
        };
        let twin = self.list.iter().find(is_twin);
        (twin.is_some() || !known.is_empty()).then(|| Doubt {
            claimed: claimed.to_owned(),
            twin: twin.map(|twin| twin.name().into()),
        })
    }

    /// How this host is doing, with what only the list can tell.
    pub(super) fn status_with(&self, host: &Host, core: &Entity<Core>, cx: &App) -> HostStatus {
        let core = core.read(cx);
        match stranger(core) {
            Some(claimed) => match self.doubt(host, claimed) {
                Some(doubt) => HostStatus::Doubt(doubt),
                None => HostStatus::Connecting,
            },
            None => HostStatus::of(core),
        }
    }

    /// The user agrees that this is the server of the host.
    pub fn accept(&mut self, id: &HostId, doubt: &Doubt, cx: &mut Context<Self>) {
        self.want(id);
        if let Some(index) = self.position(id) {
            self.know(index, doubt.claimed.clone(), cx);
        }
    }

    fn know(&mut self, index: usize, host_id: String, cx: &mut Context<Self>) {
        let host = &mut self.list[index];
        if let (Some(saved), Some(core)) = (&mut host.saved, &host.core) {
            saved.host_id.clone_from(&host_id);
            core.read(cx).rex().expect(host_id);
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
            // Without its `https://`, the next run could speak to it in the clear.
            if core.rex().has_https() && !saved.address.contains("://") {
                let address = format!("https://{}", saved.address);
                self.list[index]
                    .saved
                    .iter_mut()
                    .for_each(|saved| saved.address.clone_from(&address));
                self.save(cx);
                continue;
            }
            let claimed = stranger(core).filter(|claimed| saved.host_id != *claimed);
            let claimed = claimed.map(str::to_owned);
            if let Some(claimed) = claimed.filter(|claimed| self.doubt(host, claimed).is_none()) {
                self.know(index, claimed, cx);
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
