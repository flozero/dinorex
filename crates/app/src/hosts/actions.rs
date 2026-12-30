//! What the actions about hosts do. The host is the one of the argument, else the one of the
//! menu, else the user chooses it.

use super::{HERE, Host, HostFilter, HostId, get, list, named, shared};
use crate::actions::Args;
use crate::palette::{AddHost, For, HostList};
use crate::workspace::Workspace;
use dinorex_ui::{Notice, NoticeKind, Settings};
use gpui::{App, Context, Window};
use rex_client::{Address, BlockSpec};

type Cx<'a, 'b> = &'a mut Context<'b, Workspace>;
type WhyNot = Option<&'static str>;

fn asked_about(args: &Args, w: &Workspace, cx: &App) -> Option<HostId> {
    match args.text("host") {
        Some(name) => named(name, cx).map(|host| host.id.clone()),
        None => w.host_of_menu().cloned(),
    }
}

/// Why this cannot be done with any host, or with the one that is named.
fn why_not(purpose: For, args: &Args, w: &Workspace, cx: &App) -> WhyNot {
    let takes = |host: &Host| purpose.takes(host, cx);
    let is_named = args.text("host").is_some();
    let can = match asked_about(args, w, cx) {
        Some(host) => get(&host, cx).is_some_and(takes),
        None if is_named => return Some("There is no such host."),
        None => list(cx).iter().any(takes),
    };
    (!can).then_some("There is no host to do this with.")
}

fn choose(purpose: For, w: &mut Workspace, args: &Args, window: &mut Window, cx: Cx) {
    let name = w.typed_session(cx).filter(|_| purpose == For::NewSession);
    match asked_about(args, w, cx) {
        Some(host) => {
            if name.is_some() {
                w.close_palette(window, cx);
            }
            act(purpose, &host, name, w, window, cx);
        }
        None => w.toggle_page(HostList::new(purpose, name), None, window, cx),
    }
}

/// `name`: the one of the new session.
pub fn act(
    purpose: For,
    host: &HostId,
    name: Option<String>,
    w: &mut Workspace,
    window: &mut Window,
    cx: Cx,
) {
    let hosts = shared(cx).clone();
    match purpose {
        For::Switch => w.go_to_host(host, window, cx),
        For::NewSession => w.on_host(host, window, cx, |w, _, cx| w.new_session(name, cx)),
        For::Connect => hosts.update(cx, |hosts, cx| hosts.connect(host, cx)),
        For::Disconnect => hosts.update(cx, |hosts, cx| hosts.disconnect(host, cx)),
        For::Remove => ask_remove(host, w, cx),
    }
}

/// One function for each action: the list of the actions has only functions.
macro_rules! actions {
    ($($run:ident, $refuse:ident => $purpose:ident;)*) => {
        $(
            pub fn $run(w: &mut Workspace, args: &Args, window: &mut Window, cx: Cx) {
                choose(For::$purpose, w, args, window, cx);
            }

            pub fn $refuse(args: &Args, w: &Workspace, cx: &App) -> WhyNot {
                why_not(For::$purpose, args, w, cx)
            }
        )*
    };
}

actions! {
    switch, cannot_switch => Switch;
    new_session, cannot_make_session => NewSession;
    connect, cannot_connect => Connect;
    disconnect, cannot_disconnect => Disconnect;
    remove, cannot_remove => Remove;
}

/// Where New Session makes one: on this computer while the host of the window is away. After a cut
/// that the window does not show, it stays on that host: what is typed next is for it.
fn near(w: &Workspace, cx: &App) -> Option<HostId> {
    let is_up = |id: &HostId| {
        let core = get(id, cx).and_then(|host| host.core.as_ref());
        core.is_some_and(|core| !core.read(cx).is_down())
    };
    [w.host(cx).clone(), HERE].into_iter().find(is_up)
}

pub fn cannot_make_one(_: &Args, w: &Workspace, cx: &App) -> WhyNot {
    near(w, cx)
        .is_none()
        .then_some("The Rex server is not connected.")
}

pub fn new_session_near(w: &mut Workspace, _: &Args, window: &mut Window, cx: Cx) {
    if let Some(host) = near(w, cx) {
        w.on_host(&host, window, cx, |w, _, cx| w.new_session(None, cx));
    }
}

pub fn add(w: &mut Workspace, _: &Args, window: &mut Window, cx: Cx) {
    w.open_page(AddHost::default(), window, cx);
}

fn ask_remove(host: &HostId, w: &mut Workspace, cx: Cx) {
    let Some(name) = get(host, cx).map(Host::name) else {
        return;
    };
    let host = host.clone();
    let remove = move |_: &mut Window, cx: &mut App| {
        let hosts = shared(cx).clone();
        hosts.update(cx, |hosts, cx| hosts.remove(&host, cx));
    };
    let notice = Notice::new(NoticeKind::Warning, format!("Remove {name}?"))
        .detail("Its sessions go on over there.")
        .button("Remove", remove)
        .about("remove-host");
    w.notify(notice, cx);
}

fn with_menu_host(w: &Workspace, cx: Cx, run: impl FnOnce(&HostId, &mut App)) {
    if let Some(host) = w.host_of_menu().or(Some(w.host(cx))).cloned() {
        run(&host, cx);
    }
}

pub fn edit(w: &mut Workspace, args: &Args, window: &mut Window, cx: Cx) {
    let host = asked_about(args, w, cx).filter(|host| *host != HERE);
    w.edit_host(host, window, cx);
}

pub fn pair_device(w: &mut Workspace, _: &Args, window: &mut Window, cx: Cx) {
    w.pair_device(window, cx);
}

/// Only the server's own socket can pair.
pub fn cannot_pair(_: &Args, _: &Workspace, cx: &App) -> WhyNot {
    let here = super::here(cx).map(|core| core.read(cx));
    let can = here.is_some_and(|here| here.is_same_computer() && here.state().is_connected());
    (!can).then_some("The Rex server of this computer is not connected.")
}

pub fn retry(w: &mut Workspace, _: &Args, _: &mut Window, cx: Cx) {
    with_menu_host(w, cx, |host, cx| {
        let hosts = shared(cx).clone();
        hosts.update(cx, |hosts, cx| hosts.retry(host, cx));
    });
}

/// Leaves only this host in the sidebar, or shows every host again.
pub fn filter(w: &mut Workspace, _: &Args, window: &mut Window, cx: Cx) {
    if w.host_filter != HostFilter::All {
        return w.filter_hosts(HostFilter::All, cx);
    }
    let host = w.host_of_menu().unwrap_or(w.host(cx)).clone();
    let only = HostFilter::only(&host);
    w.on_host(&host, window, cx, |w, _, cx| w.filter_hosts(only, cx));
}

pub fn show_all(w: &mut Workspace, _: &Args, _: &mut Window, cx: Cx) {
    w.filter_hosts(HostFilter::All, cx);
}

pub fn show_online(w: &mut Workspace, _: &Args, _: &mut Window, cx: Cx) {
    w.filter_hosts(HostFilter::Online, cx);
}

/// Shows or hides one host. Without its name, opens the menu to choose.
pub fn show_one(w: &mut Workspace, args: &Args, window: &mut Window, cx: Cx) {
    match asked_about(args, w, cx) {
        Some(host) => {
            let filter = w.host_filter.toggled(&host, w.host(cx), cx);
            w.filter_hosts(filter, cx);
        }
        None => w.open_filter_menu(None, window, cx),
    }
}

pub fn cannot_filter(_: &Args, w: &Workspace, cx: &App) -> WhyNot {
    if w.is_for_one_tab() || !Settings::get(cx).toolbar_placement.is_sidebar() {
        return Some("The window has no sidebar.");
    }
    (!super::has_remote(cx)).then_some("There is only this computer.")
}

/// The page with its question or its error.
pub fn show(w: &mut Workspace, _: &Args, _: &mut Window, cx: Cx) {
    with_menu_host(w, cx, super::news::open);
}

fn shift(w: &mut Workspace, by: isize, cx: Cx) {
    with_menu_host(w, cx, |host, cx| {
        let place = list(cx).iter().skip(1).position(|other| other.id == *host);
        let to = place.and_then(|place| place.checked_add_signed(by));
        let hosts = shared(cx).clone();
        if let Some(to) = to {
            hosts.update(cx, |hosts, cx| hosts.move_to(host, to, cx));
        }
    });
}

pub fn move_up(w: &mut Workspace, _: &Args, _: &mut Window, cx: Cx) {
    shift(w, -1, cx);
}

pub fn move_down(w: &mut Workspace, _: &Args, _: &mut Window, cx: Cx) {
    shift(w, 1, cx);
}

/// Runs the installer of `rex` in a tab of this computer. It asks before it does anything.
pub fn install_rex(host: &HostId, w: &mut Workspace, window: &mut Window, cx: Cx) {
    let saved = get(host, cx).and_then(|host| host.saved.as_ref());
    let Some(Ok(Address::Ssh(address))) = saved.map(|saved| Address::read(&saved.address)) else {
        return;
    };
    let command = ["rex", "server", "install", &address.without_socket()];
    let command = BlockSpec::command(&command);
    w.on_host(&HERE, window, cx, |w, _, cx| w.open_in_tab(command, cx));
}
