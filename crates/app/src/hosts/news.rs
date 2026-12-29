//! Tells the user when a host needs him. What he has just asked for opens its page at once. For
//! the rest, such as a host that comes back while he works on something else, a notice waits.

use super::{HostId, HostStatus, Hosts, get, list, status};
use crate::palette::HostPage;
use crate::shell::{self, Shell};
use crate::windows;
use dinorex_ui::{Notice, NoticeKind};
use gpui::{App, Entity, Global, SharedString};
use std::collections::HashMap;

/// What was told last about each host.
#[derive(Default)]
struct Told(HashMap<HostId, HostStatus>);

impl Global for Told {}

pub fn start(hosts: &Entity<Hosts>, cx: &mut App) {
    cx.set_global(Told::default());
    cx.observe(hosts, |hosts, cx| follow(&hosts, cx)).detach();
}

fn topic(host: &HostId) -> SharedString {
    format!("host:{host}").into()
}

fn follow(hosts: &Entity<Hosts>, cx: &mut App) {
    let now: HashMap<_, _> = list(cx)
        .iter()
        .filter(|host| !host.is_here())
        .map(|host| (host.id.clone(), status(host, cx)))
        .collect();
    let before = std::mem::take(&mut cx.global_mut::<Told>().0);
    for (id, status) in &now {
        if before.get(id) != Some(status) {
            tell(hosts, id, status, cx);
        }
    }
    for id in before.keys().filter(|id| !now.contains_key(*id)) {
        shell::dismiss(topic(id), cx);
    }
    cx.global_mut::<Told>().0 = now;
}

fn tell(hosts: &Entity<Hosts>, id: &HostId, status: &HostStatus, cx: &mut App) {
    // It is on its way: the user still waits for it.
    if *status == HostStatus::Connecting {
        return shell::dismiss(topic(id), cx);
    }
    let is_wanted = hosts.update(cx, |hosts, _| hosts.take_wanted(id));
    if !status.needs_user() {
        // The sidebar shows a host that is only offline.
        shell::dismiss(topic(id), cx);
        if is_wanted && status.can_retry() {
            open(id, cx);
        }
        return;
    }
    if is_wanted {
        // An answer can lead to another question.
        hosts.update(cx, |hosts, _| hosts.want(id));
        shell::dismiss(topic(id), cx);
        return open(id, cx);
    }
    let Some(name) = get(id, cx).map(|host| host.name()) else {
        return;
    };
    let (kind, title, button) = match status {
        HostStatus::Failed(_) => (
            NoticeKind::Error,
            format!("{name} Is Not Connected"),
            "Details",
        ),
        HostStatus::Doubt(_) => (
            NoticeKind::Warning,
            format!("Is It Really {name}?"),
            "Answer",
        ),
        HostStatus::Waits(_) => (NoticeKind::Info, format!("{name} Is Waiting"), "Show"),
        _ => (NoticeKind::Info, format!("{name} Has a Question"), "Answer"),
    };
    let host = id.clone();
    let notice = Notice::new(kind, title)
        .detail(status.text())
        .button(button, move |_, cx| open(&host, cx))
        .about(topic(id));
    shell::notify(notice, cx);
}

/// Shows the page of the host in the window used last.
pub fn open(id: &HostId, cx: &mut App) {
    let id = id.clone();
    // That window may be in the middle of an update.
    cx.defer(move |cx| {
        let window = windows::last(cx).and_then(|window| window.downcast::<Shell>());
        let Some(window) = window else { return };
        // It fails only when the window has just closed.
        let _ = window.update(cx, |shell, window, cx| {
            shell.workspace.update(cx, |workspace, cx| {
                if let Some(page) = HostPage::new(&id, cx) {
                    workspace.open_page(page, window, cx);
                }
            })
        });
    });
}
