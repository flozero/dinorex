//! Actions between the app and the server, both ways.
//!
//! - `rex do`, scripts and `init.lua` ask the app to perform one of its actions.
//! - The app asks the server to run the actions of `init.lua` and of the blocks, and performs
//!   what they want in return.
//!
//! The questions of `init.lua` to the user are in `prompts.rs`.

use crate::actions::{self, Call, NotDone};
use crate::core::Core;
use crate::keymap::{self, Binding, Key, ServerAction};
use crate::palette::Arguments;
use crate::shell::Shell;
use crate::workspace::{Named, Workspace};
use crate::{failure, windows};
use dinorex_ui::Settings;
use gpui::{App, Context, Entity, Window};
use rex_client::{BlockId, Input, KeyAction, Origin, Perform, Refusal, SessionId, Update};
use serde_json::Value;

/// The action of a key that is bound to a function of `init.lua`.
const FUNCTION: &str = "client.key.forward";

/// Answers what the server asks.
pub fn start(core: &Entity<Core>, cx: &mut App) {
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

/// Performs an action for someone else, in the window used last.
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
    let window = windows::last(cx).and_then(|window| window.downcast::<Shell>());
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
    let Some(action) = keymap::get(cx).server_action(name) else {
        return Some("There is no such action.");
    };
    if !workspace.core().read(cx).state().is_connected() {
        return Some("The Rex server is not connected.");
    }
    let block_type = action.block_type()?;
    match workspace.current_block(cx) {
        Some(block) if block.creator != block_type => Some("The pane is of another type."),
        Some(block) if block.availability.is_some() => Some("The block does not work now."),
        Some(_) => None,
        None => Some("There is no pane."),
    }
}

/// What people can do in the current pane, besides the actions of the app.
pub fn block_actions<'a>(workspace: &Workspace, cx: &'a App) -> Vec<&'a ServerAction> {
    let Some(block) = workspace.current_block(cx) else {
        return Vec::new();
    };
    let actions = keymap::get(cx).server_actions().iter();
    let is_here = |action: &&ServerAction| {
        // Those without title are for scripts.
        action.block_type() == Some(&block.creator) && !action.title.is_empty()
    };
    actions.filter(is_here).collect()
}

/// The key of an action that needs arguments: with it, the block asks for them itself.
pub fn asking_key(call: &Call, cx: &App) -> Option<Key> {
    let action = keymap::get(cx).server_action(&call.name)?;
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
    let about = match pane.clone() {
        Some((session, block)) => Some(Named::Pane(session, block)),
        None => workspace.current_session().map(Named::Session),
    };
    if let (Some(key), Some(pane)) = (asking_key(call, cx), &pane) {
        return press_key(workspace, &key, pane, cx);
    }
    if origin != Origin::Api
        && let Some(page) = Arguments::of(call, cx)
    {
        return workspace.open_page(page, window, cx);
    }
    let rex = workspace.core().read(cx).rex();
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
        for action in actions {
            let call = Call {
                name: action.action.into(),
                args: actions::Args(action.args),
            };
            let about = about.clone();
            let _ = workspace.update_in(cx, |workspace, window, cx| {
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
