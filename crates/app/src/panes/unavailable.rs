//! Over a pane whose block does not work now: its plugin has failed, or is starting again.

use super::ended::{close_button, says};
use crate::core::Core;
use crate::failure;
use crate::workspace::{Named, Workspace};
use dinorex_ui::{Icon, PillKind, Theme, pill_button};
use gpui::{AnyElement, App, Div, Entity, Stateful, Window, prelude::*};
use rex_client::{Availability, Block};
use serde_json::json;

/// What happens to the block. The server adds reasons over time, and says them in a sentence.
fn sentence(why: &Availability) -> String {
    match why.reason.as_str() {
        "plugin_removed" => "The plugin of this block is not there any more.".to_owned(),
        "plugin_failed" => "The plugin of this block did not start.".to_owned(),
        "plugin_crashed" => "The plugin of this block has stopped.".to_owned(),
        "plugin_restarting" => "The plugin is starting again…".to_owned(),
        "restoring" => "The block is coming back…".to_owned(),
        _ if why.message.is_empty() => "This block cannot be used now.".to_owned(),
        _ => failure::sentence(&why.message),
    }
}

/// Whether it ends by itself in a moment.
fn is_passing(why: &Availability) -> bool {
    matches!(why.reason.as_str(), "plugin_restarting" | "restoring")
}

pub fn unavailable(
    workspace: &Entity<Workspace>,
    pane: Named,
    block: &Block,
    window: &Window,
    cx: &App,
) -> Option<AnyElement> {
    let why = block.availability.as_ref()?;
    let theme = Theme::get(cx);
    if is_passing(why) {
        let icon = (Icon::Retry, theme.surfaces.text_secondary);
        return Some(says(icon, sentence(why), Vec::new(), window, cx));
    }
    let core = workspace.read(cx).core();
    let kind = core.read(cx).state().catalog.block_type(&block.flavor);
    let restart = kind
        .and_then(|kind| kind.plugin.clone())
        .map(|plugin| restart_button(core, plugin, cx));
    let mut buttons = Vec::from_iter(restart);
    buttons.push(close_button(workspace, pane, cx));
    let icon = (Icon::Warning, theme.palette.warning);
    Some(says(icon, sentence(why), buttons, window, cx))
}

fn restart_button(core: &Entity<Core>, plugin: String, cx: &App) -> Stateful<Div> {
    let core = core.clone();
    pill_button("restart-plugin", "Try Again", PillKind::Main, cx).on_click(move |_, _, cx| {
        let rex = core.read(cx).rex();
        let answer = rex.call("server.plugin_restart", json!({ "name": plugin }));
        cx.spawn(async move |cx| {
            if let Err(error) = answer.await {
                cx.update(|cx| failure::tell(&error, cx));
            }
        })
        .detach();
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_reason_is_said_in_the_words_of_the_server() {
        let why = |reason: &str, message: &str| Availability {
            state: "unavailable".into(),
            reason: reason.into(),
            message: message.into(),
            retry_at: None,
        };
        assert_eq!(
            sentence(&why("on_fire", "the block burns")),
            "The block burns."
        );
        assert!(!sentence(&why("on_fire", "")).is_empty());
        assert!(is_passing(&why("plugin_restarting", "")));
    }
}
