//! Actions between the app and the server, both ways.
//!
//! - `rex do`, scripts and `init.lua` ask the app to perform one of its actions.
//! - The app asks the server to run the actions of `init.lua` and of the blocks, and performs
//!   what they want in return.
//!
//! The questions of `init.lua` to the user are in `prompts.rs`.

use crate::actions::{self, Action, Call, NotDone};
use crate::core::Core;
use crate::hosts::HERE;
use crate::keymap::{self, Binding, Key, ServerAction};
use crate::palette::Arguments;
use crate::shell::Shell;
use crate::workspace::{Named, Workspace};
use crate::{failure, hosts, tunnels, windows};
use dinorex_ui::{Notice, NoticeKind, Settings};
use gpui::{App, Context, Entity, Window};
use rex_client::{BlockId, Input, KeyAction, Origin, Perform, Refusal, SessionId, Update};
use serde_json::Value;

/// The action of a key that is bound to a function of `init.lua`.
const FUNCTION: &str = "client.key.forward";

/// Answers what the server asks.
pub fn start(core: &Entity<Core>, cx: &mut App) {
    if !core.read(cx).is_same_computer() {
        return start_far(core, cx);
    }
    let answer = |core: Entity<Core>, update: &Update, cx: &mut App| {
        if let Update::Perform(asked) = update {
            let answer = perform(asked, cx).map(|()| Value::Null);
            let reply = core.read(cx).rex().answer(&asked.call_id, answer);
            // Who asked may be gone.
            cx.spawn(async move |_| drop(reply.await)).detach();
        }
    };
    cx.subscribe(core, answer).detach();
}

/// Performs an action for a program of this computer, in the window used last that shows it.
fn perform(asked: &Perform, cx: &mut App) -> Result<(), Refusal> {
    let refused = |why: &str| Err(Refusal::new("refused", why));
    if !Settings::get(cx).allow_remote_control {
        return refused("Remote control is off in the settings of dinorex.");
    }
    if actions::find(&asked.action).is_none() {
        return Err(Refusal::new(
            "not_supported",
            "There is no such action in dinorex.",
        ));
    }
    let call = Call {
        name: asked.action.clone().into(),
        args: actions::Args(asked.args.clone()),
    };
    let about = asked
        .session
        .clone()
        .map(|session| match asked.block.clone() {
            Some(block) => Named::Pane(session, block),
            None => Named::Session(session),
        });
    // The window can show another computer, where this must not happen.
    let window = windows::last_on(&HERE, cx);
    let is_free = actions::find(&asked.action).is_some_and(Action::is_about_the_app);
    let (window, about) = match window {
        None if is_free => (
            windows::last(cx).and_then(|it| it.downcast::<Shell>()),
            None,
        ),
        None if windows::last(cx).is_some() => {
            return refused("No window of dinorex shows this computer.");
        }
        window => (window, about),
    };
    let done = window.and_then(|window| {
        let perform = |shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
            shell.workspace.clone().update(cx, |workspace, cx| {
                workspace.perform_about(about, Origin::Api, &call, window, cx)
            })
        };
        window.update(cx, perform).ok()
    });
    match done {
        Some(Ok(())) => Ok(()),
        Some(Err(NotDone::Unavailable(why))) => refused(why),
        Some(Err(NotDone::Wrong(why))) => refused(&why),
        None => refused("dinorex has no window."),
    }
}

/// Why an action of the server cannot run now.
pub fn why_not(name: &str, workspace: &Workspace, cx: &App) -> Option<&'static str> {
    let Some(action) = server_action(name, cx) else {
        return Some("There is no such action.");
    };
    if !workspace.core().read(cx).state().is_connected() {
        return Some("The Rex server is not connected.");
    }
    let Some(block_type) = action.block_type() else {
        // `init.lua` is the one of this computer.
        let is_here = *workspace.host(cx) == HERE;
        return (!is_here)
            .then_some("It is an action of this computer, and the window shows another.");
    };
    match workspace.current_block(cx) {
        Some(block) if block.creator != block_type => Some("The pane is of another type."),
        Some(block) if block.availability.is_some() => Some("The block does not work now."),
        Some(_) => None,
        None => Some("There is no pane."),
    }
}

/// An action of `init.lua`, or of a type of block. Another host can have types that this computer
/// does not know. It cannot take the name of an action of the app, which would run in its place.
pub fn server_action(name: &str, cx: &App) -> Option<ServerAction> {
    if actions::find(name).is_some() {
        return None;
    }
    if let Some(action) = keymap::get(cx).server_action(name) {
        return Some(action.clone());
    }
    hosts::cores(cx).find_map(|core| {
        let action = core.read(cx).state().catalog.action(name)?;
        Some(ServerAction::from(action))
    })
}

/// What people can do in the current pane, besides the actions of the app.
pub fn block_actions(workspace: &Workspace, cx: &App) -> Vec<ServerAction> {
    let Some(block) = workspace.current_block(cx) else {
        return Vec::new();
    };
    let catalog = &workspace.core().read(cx).state().catalog;
    let actions = catalog.actions_of(&block.flavor);
    let actions = actions.filter_map(|action| server_action(&action.name, cx));
    let is_here = |action: &ServerAction| {
        // Those without title are for scripts.
        action.block_type() == Some(&block.creator) && !action.title.is_empty()
    };
    actions.filter(is_here).collect()
}

/// The key of an action that needs arguments: with it, the block asks for them itself.
pub fn asking_key(call: &Call, cx: &App) -> Option<Key> {
    let action = server_action(&call.name, cx)?;
    let asks = action.needs_arguments() && call.args.is_empty();
    asks.then(|| action.block_keys().next())?
}

/// Runs an action of `init.lua` or of a block, then what it asks the app to do. That is about the
/// pane it started from, wherever the focus is by then.
pub fn run(
    workspace: &mut Workspace,
    call: &Call,
    origin: Origin,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let pane = workspace.current_pane(cx);
    let place = pane.as_ref().map(|(session, block)| (session, block));
    let about = workspace.here(cx);
    if let (Some(key), Some(pane)) = (asking_key(call, cx), &pane) {
        return press_key(workspace, &key, pane, cx);
    }
    if origin != Origin::Api
        && let Some(page) = Arguments::of(call, cx)
    {
        return workspace.open_page(page, window, cx);
    }
    let core = workspace.core().read(cx);
    let (rex, is_here) = (core.rex(), core.is_same_computer());
    let answer = rex.run_action(&call.name, &call.args.0, origin, place);
    cx.spawn_in(window, async move |workspace, cx| {
        let actions = match answer.await {
            Ok(answer) => answer.client_actions,
            Err(error) => {
                // It fails only when the window has closed.
                let _ = cx.update(|_, cx| failure::tell(&error, cx));
                return;
            }
        };
        // Only this computer can use the app. A remote host has its own ways to ask: `start_far`.
        for action in actions.into_iter().filter(|_| is_here) {
            let call = Call {
                name: action.action.into(),
                args: actions::Args(action.args),
            };
            let about = about.clone();
            let _ = workspace.update_in(cx, |workspace, window, cx| {
                // The user can have gone to another computer meanwhile.
                if *workspace.host(cx) != HERE {
                    return;
                }
                if let Err(why) = workspace.perform_about(about, origin, &call, window, cx) {
                    eprintln!("dinorex: {} did not run: {why:?}", call.name);
                }
            });
        }
    })
    .detach();
}

/// The block gets the key as from the keyboard.
pub fn press_key(
    workspace: &Workspace,
    key: &Key,
    (session, block): &(SessionId, BlockId),
    cx: &mut Context<Workspace>,
) {
    workspace.core().clone().update(cx, |core, cx| {
        for action in [KeyAction::Press, KeyAction::Release] {
            let key = Input::Key(key.for_server(action));
            core.act(cx, |rex| rex.input(session, block, &key));
        }
    });
}

/// Whether this shortcut is a function of `init.lua`.
pub fn is_function(binding: &Binding) -> bool {
    binding.action == FUNCTION
}

/// Gives a key to the function it is bound to. The server gives it to the program when the
/// function does not want it.
pub fn send_key(
    workspace: &Workspace,
    binding: &Binding,
    key: &rex_client::Key,
    cx: &mut Context<Workspace>,
) {
    let (session, block) = match workspace.current_pane(cx) {
        Some((session, block)) => (Some(session), Some(block)),
        None => (workspace.current_session(), None),
    };
    let Some(session) = session else { return };
    let keys = binding.server_keys();
    let before = keys.split_last().map_or(&[][..], |(_, before)| before);
    let before: Vec<_> = before.iter().map(ToString::to_string).collect();
    let rex = workspace.core().read(cx).rex();
    let answer = rex.send_key(&session, block.as_ref(), key, &before);
    cx.spawn(async move |_, cx| {
        if let Err(error) = answer.await {
            cx.update(|cx| failure::tell(&error, cx));
        }
    })
    .detach();
}

/// What a program can ask this app to open.
const OPEN: &str = "client.url.open";

/// Listens to a host that is not this computer. It is not trusted: remote control is always off
/// for it. It can only propose something to open, and the user decides.
pub fn start_far(core: &Entity<Core>, cx: &mut App) {
    let answer = |core: Entity<Core>, update: &Update, cx: &mut App| {
        let Update::Perform(asked) = update else {
            return;
        };
        let answer = match asked.action.as_str() {
            OPEN => propose(&core, asked, cx),
            _ => Err(Refusal::new(
                "refused",
                "Remote control is off for remote hosts.",
            )),
        };
        let reply = core
            .read(cx)
            .rex()
            .answer(&asked.call_id, answer.map(|()| Value::Null));
        // Who asked may be gone.
        cx.spawn(async move |_| drop(reply.await)).detach();
    };
    cx.subscribe(core, answer).detach();
}

/// A notice with the link, that the user opens or not.
fn propose(core: &Entity<Core>, asked: &Perform, cx: &mut App) -> Result<(), Refusal> {
    let refused = |why: &str| Err(Refusal::new("refused", why));
    let url = asked.args.get("url").and_then(Value::as_str);
    let Some(url) = url.filter(|url| can_propose(url)) else {
        return refused("Only web addresses can be opened from a remote host.");
    };
    let port = returns_to(asked.args.get("forward"));
    let session = asked.session.clone();
    let sessions = &core.read(cx).state().sessions;
    let session = session.or_else(|| Some(sessions.first()?.id.clone()));
    let name = hosts::name_of(core.read(cx).host(), cx);
    let (link, from) = (url.to_owned(), core.clone());
    // First: the address can be longer than the notice.
    let detail = match port {
        Some(port) => format!(
            "Opens port {port} here for {} minutes at most, to come back.\n{url}",
            tunnels::LONGEST.as_secs() / 60
        ),
        None => url.to_owned(),
    };
    let notice = Notice::new(NoticeKind::Info, format!("{name} Wants to Open a Link"))
        .detail(detail)
        .about(format!("open:{}", core.read(cx).host()))
        .button("Open", move |_, cx| match (port, session.clone()) {
            (Some(port), Some(session)) => tunnels::sign_in(&from, session, port, link.clone(), cx),
            _ => cx.open_url(&link),
        });
    crate::shell::notify(notice, cx);
    Ok(())
}

fn can_propose(url: &str) -> bool {
    const LONGEST: usize = 8192;
    let start = url.to_ascii_lowercase();
    let rest = start
        .strip_prefix("https://")
        .or(start.strip_prefix("http://"));
    // The notice shows the start of the address. `https://known.example@other.example` goes to
    // the other one.
    let place = rest.and_then(|rest| rest.split(['/', '?', '#', '\\']).next());
    let is_web = place.is_some_and(|place| !place.is_empty() && !place.contains('@'));
    is_web && url.len() <= LONGEST && !url.contains(|letter: char| letter.is_control())
}

/// The port of the server that a sign-in comes back to. Only the server itself: this must not lead
/// to the other computers of its network.
fn returns_to(forward: Option<&Value>) -> Option<u16> {
    let forward = forward?;
    let host = forward["host"].as_str().unwrap_or("localhost");
    let is_itself = ["localhost", "127.0.0.1", "::1", "[::1]"].contains(&host);
    let port = u16::try_from(forward["port"].as_u64()?).ok()?;
    // The system keeps the first ones for its own services.
    (is_itself && port >= 1024).then_some(port)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_remote_host_proposes_only_web_addresses() {
        assert!(can_propose("https://example.com/a?b=c"));
        for url in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://a\n.b",
            "ssh://a",
            "",
        ] {
            assert!(!can_propose(url), "{url}");
        }
    }

    #[test]
    fn a_sign_in_comes_back_to_the_server_only() {
        assert_eq!(
            returns_to(Some(&json!({"port": 8123, "host": "127.0.0.1"}))),
            Some(8123)
        );
        assert_eq!(
            returns_to(Some(&json!({"port": 8123, "host": "10.0.0.1"}))),
            None
        );
        assert_eq!(returns_to(Some(&json!({"port": 22}))), None);
        assert_eq!(returns_to(Some(&json!({"port": 99999}))), None);
        assert_eq!(returns_to(None), None);
    }
}
