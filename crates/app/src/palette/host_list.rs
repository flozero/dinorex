//! Chooses a host for an action, and adds one by its address.

use super::{Choice, Content, Then};
use crate::hosts::{self, Host, HostId, HostStatus, Look, Wrong, actions};
use crate::workspace::Workspace;
use dinorex_ui::Icon;
use dinorex_ui::picker::{Item, Mode, Page, Section};
use gpui::{App, Context, SharedString};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum For {
    Switch,
    NewSession,
    Connect,
    Disconnect,
    Remove,
}

impl For {
    pub fn title(self) -> &'static str {
        match self {
            Self::Switch => "Switch Host",
            Self::NewSession => "New Session on Host",
            Self::Connect => "Connect Host",
            Self::Disconnect => "Disconnect Host",
            Self::Remove => "Remove Host",
        }
    }

    pub fn takes(self, host: &Host, cx: &App) -> bool {
        let status = hosts::status(host, cx);
        match self {
            Self::Switch => host.core.is_some(),
            Self::NewSession => status.is_connected(),
            Self::Connect => host.core.is_none() && !matches!(status, HostStatus::SameAs(_)),
            Self::Disconnect => !host.is_here() && host.core.is_some(),
            Self::Remove => !host.is_here(),
        }
    }
}

pub struct HostList {
    purpose: For,
    /// For the new session.
    name: Option<String>,
}

impl HostList {
    pub fn new(purpose: For) -> Self {
        Self {
            purpose,
            name: None,
        }
    }

    pub fn for_session(name: &str) -> Self {
        let name = Some(name.trim().to_owned());
        Self {
            purpose: For::NewSession,
            name: name.filter(|name| !name.is_empty()),
        }
    }
}

impl Content for HostList {
    fn page(&self, workspace: &Workspace, cx: &App) -> Page {
        let purpose = self.purpose;
        let hosts = hosts::list(cx).iter();
        let hosts = hosts.filter(|host| purpose.takes(host, cx));
        let item = |host: &Host| {
            Item::new(host.id.clone(), host.name())
                .icon(host.icon())
                .detail(hosts::status(host, cx).text())
                .checked(purpose == For::Switch && host.id == *workspace.host(cx))
        };
        let mut sections = vec![Section::new(hosts.map(item).collect())];
        if matches!(purpose, For::Switch | For::NewSession) {
            sections.push(Section::after_line(vec![
                Item::new(ADD, "Add Remote Host…")
                    .icon(Icon::HostPlus)
                    .opens_page(),
            ]));
        }
        let mut page = Page::new("host-list", "Search hosts…", sections).titled(purpose.title());
        page.note = self.name.clone().map(|name| format!("“{name}”").into());
        page
    }

    fn choose(&mut self, choice: Choice, _: &mut Workspace, _: &mut Context<Workspace>) -> Then {
        let (purpose, name) = (self.purpose, self.name.clone());
        match choice {
            Choice::Item(item) if item == ADD => Then::Open(Box::new(AddHost::default())),
            Choice::Item(host) => Then::act(move |w, window, cx| {
                actions::act(purpose, &host, name, w, window, cx);
            }),
            _ => Then::Stay,
        }
    }
}

const ADD: &str = "add";

/// Types the address of a new host.
#[derive(Default)]
pub struct AddHost(String);

impl Content for AddHost {
    fn page(&self, _: &Workspace, _: &App) -> Page {
        let mode = Mode::Text {
            confirm: "Connect to".into(),
        };
        let mut page = Page::new("add-host", "ssh://me@studio, or a name", Vec::new())
            .titled("Add Remote Host")
            .mode(mode);
        page.message = Some(
            "The computer needs Rex. ssh:// uses your own ssh settings and keys. Without it, the \
             address is the one of a Rex server on the network."
                .into(),
        );
        page
    }

    fn typed(&mut self, text: &str, _: &mut Workspace, _: &mut Context<Workspace>) {
        self.0 = text.to_owned();
    }

    fn choose(&mut self, choice: Choice, _: &mut Workspace, cx: &mut Context<Workspace>) -> Then {
        let Choice::Text(address) = choice else {
            return Then::Stay;
        };
        add(&address, cx)
    }
}

/// Adds a host with this address. One that is there already is connected again.
pub fn add(address: &str, cx: &mut App) -> Then {
    match added(address, cx) {
        Ok(host) => Then::act(move |w, window, cx| w.go_to_host(&host, window, cx)),
        Err(why) => Then::Refuse(why),
    }
}

fn added(address: &str, cx: &mut App) -> Result<HostId, SharedString> {
    let address = address.trim();
    let mut hosts = hosts::list(cx).iter();
    // An address that has answered with HTTPS is saved with it.
    let with_https = format!("https://{address}");
    let known = hosts.find(|host| {
        let saved = host.saved.as_ref();
        saved.is_some_and(|saved| saved.address == address || saved.address == with_https)
    });
    let known = known.map(|host| (host.id.clone(), host.core.is_none()));
    let hosts = hosts::shared(cx).clone();
    hosts.update(cx, |hosts, cx| match known {
        Some((id, is_off)) => {
            if is_off {
                hosts.connect(&id, cx);
            }
            Ok(id)
        }
        None => {
            let added = hosts.add("", address, Look::default(), cx);
            added.map_err(|(Wrong::Address(why) | Wrong::Label(why))| why.into())
        }
    })
}
