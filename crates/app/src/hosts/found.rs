//! The hosts that the server of this computer knows, by `rex hosts add` or `init.lua`, and that
//! the user has not added here. dinorex only reads them.

use super::{Hosts, here, shared};
use gpui::App;
use rex_client::{Address, KnownHost};

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub name: String,
    pub address: String,
}

pub fn found(cx: &App) -> Vec<Found> {
    // The list of another computer is about its own network.
    let core = here(cx).map(|core| core.read(cx));
    let Some(core) = core.filter(|core| core.is_same_computer()) else {
        return Vec::new();
    };
    let hosts = shared(cx).read(cx);
    let known = core.state().known_hosts.iter();
    known.filter_map(|known| hosts.missing(known)).collect()
}

impl Hosts {
    fn missing(&self, known: &KnownHost) -> Option<Found> {
        let mut endpoints = known.endpoints.iter();
        let usable = |endpoint: &&String| Address::read(endpoint).is_ok();
        let address = endpoints.find(usable)?;
        let read = Address::read(address).ok()?;
        let is_it = |saved: &super::SavedHost| {
            let is_same = known.host_id.as_ref() == Some(&saved.host_id);
            is_same || Address::read(&saved.address).as_ref() == Ok(&read)
        };
        let is_here = known.host_id.as_ref() == Some(&self.file.this_computer);
        let mut saved = self.list.iter().filter_map(|host| host.saved.as_ref());
        if is_here || saved.any(is_it) {
            return None;
        }
        // Two hosts cannot have one name: then it takes the one of its address.
        let name = match self.check(None, known.name(), address) {
            Ok(()) => known.name(),
            Err(_) => "",
        };
        Some(Found {
            name: name.to_owned(),
            address: address.clone(),
        })
    }
}
