//! New Pane on Host: a shell that runs on another computer, in the session on screen. The server
//! of the session starts it, so the hosts are the ones that this server knows.

use super::Place;
use crate::actions::Args;
use crate::palette::{Choice, Content, Then};
use crate::untrusted::clean;
use crate::workspace::Workspace;
use dinorex_ui::Icon;
use dinorex_ui::picker::{Item, Page, Section};
use gpui::{App, Context, Window};
use rex_client::{BlockSpec, KnownHost};

const IN_TAB: &str = "tab";

pub struct PaneOnHost;

fn known<'a>(w: &Workspace, cx: &'a App) -> impl Iterator<Item = &'a KnownHost> + use<'a> {
    let state = w.core().read(cx).state();
    let own = state.server.as_ref().and_then(|own| own.host_id.as_ref());
    let hosts = state.known_hosts.iter();
    hosts.filter(move |host| host.host_id.is_none() || host.host_id.as_ref() != own)
}

fn named<'a>(name: &str, w: &Workspace, cx: &'a App) -> Option<&'a KnownHost> {
    known(w, cx).find(|host| host.id == name || host.name().eq_ignore_ascii_case(name))
}

pub fn why_not(args: &Args, w: &Workspace, cx: &App) -> Option<&'static str> {
    match args.text("host") {
        Some(name) if named(name, w, cx).is_none() => Some("The server has no such host."),
        None if known(w, cx).next().is_none() => {
            Some("The server knows no other host. Add one with `rex hosts add`.")
        }
        _ => None,
    }
}

pub fn open(w: &mut Workspace, args: &Args, window: &mut Window, cx: &mut Context<Workspace>) {
    let Some(name) = args.text("host") else {
        return w.toggle_page(PaneOnHost, None, window, cx);
    };
    if let Some(host) = named(name, w, cx) {
        let shell = shell_on(&host.id);
        w.open_block(shell, Place::BestSide, cx);
    }
}

/// Its own shell, in its own home: the ones of this computer mean nothing there.
fn shell_on(host: &str) -> BlockSpec {
    BlockSpec::shell().on_host(host)
}

impl Content for PaneOnHost {
    fn page(&self, w: &Workspace, cx: &App) -> Page {
        let items = known(w, cx).map(|host| {
            // Both can come from the server of another computer.
            let address = host.endpoints.first().map(|address| clean(address, 80));
            Item::new(host.id.clone(), clean(host.name(), 60))
                .icon(Icon::Server)
                .detail(address.unwrap_or_default())
        });
        let mut page = Page::new(
            "pane-on-host",
            "Search hosts…",
            vec![Section::new(items.collect())],
        );
        page.message = Some("The Rex server of this session starts a shell there.".into());
        page.titled("New Pane on Host")
            .action(IN_TAB, "Open in New Tab", "alt-enter")
            .enter("Open Beside")
    }

    fn choose(&mut self, choice: Choice, _: &mut Workspace, _: &mut Context<Workspace>) -> Then {
        let (host, place) = match choice {
            Choice::Item(host) => (host, Place::BestSide),
            Choice::Action { item, .. } => (item, Place::Tab),
            Choice::Items(_) | Choice::Text(_) => return Then::Stay,
        };
        Then::act(move |w, _, cx| w.open_block(shell_on(&host), place, cx))
    }
}
