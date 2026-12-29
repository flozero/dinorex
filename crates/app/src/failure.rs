//! What the user hears when the server refuses something.

use crate::actions::{Call, dispatch};
use crate::hosts;
use dinorex_ui::{Notice, NoticeKind};
use gpui::{App, SharedString};
use rex_client::Error;

/// Shows the error in the window used last.
pub fn tell(error: &Error, cx: &mut App) {
    if is_gone(error) {
        return;
    }
    let mut notice = notice(error);
    // This page compares the versions, and restarts the server: the one of this computer.
    if error.is_unsupported() && !hosts::has_remote(cx) {
        notice = notice.button("See Server", |window, cx| {
            let page = Call::from("client.settings").with("page", "server");
            dispatch(page, window, cx)
        });
    }
    crate::shell::notify(notice, cx);
}

/// Shows why files did not go where the user wanted them.
pub fn tell_copy(title: &'static str, error: &Error, cx: &mut App) {
    let why = match error {
        Error::Server { message, .. } if !message.is_empty() => sentence(message),
        Error::ConnectionLost | Error::NotConnected => {
            "The connection to the server was lost. Try again.".into()
        }
        Error::File { path, reason } => {
            let name = path.file_name().unwrap_or(path.as_os_str());
            format!("{}: {reason}.", name.to_string_lossy())
        }
        error => sentence(error),
    };
    crate::shell::notify(Notice::new(NoticeKind::Error, title).detail(why), cx);
}

/// Shows why an action did nothing.
pub fn say(why: impl Into<SharedString>, cx: &mut App) {
    let notice = Notice::new(NoticeKind::Error, "Action Failed");
    crate::shell::notify(notice.detail(why), cx);
}

pub fn notice(error: &Error) -> Notice {
    let why = match error {
        error if error.is_unsupported() => "The Rex server may be too old for this.".into(),
        Error::TooLarge { .. } => "The text is too large for the Rex server.".into(),
        Error::Server { message, .. } if !message.is_empty() => sentence(message),
        error => sentence(error),
    };
    Notice::new(NoticeKind::Error, "Action Failed").detail(why)
}

/// Whether the user would miss this action.
pub fn matters(action: &str, error: &Error) -> bool {
    const QUIET: [&str; 6] = [
        // What a terminal tells by itself.
        "block.event",
        "session.own_block",
        "session.disown_block",
        // The screen already shows where the focus and the dividers are.
        "session.focus_block",
        "session.focus_window",
        "session.resize_pane",
    ];
    // A paste that did not leave.
    let is_lost = matches!(error, Error::TooLarge { .. });
    is_lost || (!QUIET.contains(&action) && !is_gone(error))
}

/// What it was about has just closed: there is nothing more to say.
fn is_gone(error: &Error) -> bool {
    matches!(error, Error::Unknown(_)) || error.code() == Some("not_found")
}

/// Errors start with a small letter and have no point at the end. After its first line, an error of
/// Lua says where it was.
pub fn sentence(error: impl ToString) -> String {
    let text = error.to_string();
    let text = text.lines().next().unwrap_or_default();
    let mut letters = text.chars();
    let Some(first) = letters.next() else {
        return String::new();
    };
    let end = if text.ends_with('.') { "" } else { "." };
    format!("{}{}{end}", first.to_uppercase(), letters.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(code: &str) -> Error {
        Error::Server {
            method: "session.set_label".into(),
            code: code.into(),
            status: 400,
            message: "the label is too long".into(),
        }
    }

    #[test]
    fn only_what_the_user_asked_for_matters() {
        assert!(matters("session.set_label", &refused("invalid")));
        assert!(!matters("session.set_label", &refused("not_found")));
        assert!(!matters("block.event", &refused("invalid")));
        assert!(!matters("session.focus_block", &Error::ConnectionLost));
        let method = "block.event".to_string();
        assert!(matters("block.event", &Error::TooLarge { method }));
    }

    #[test]
    fn errors_become_sentences() {
        let stopped = sentence(Error::ServerNotRunning);
        assert_eq!(stopped, "The Rex server is not running.");
        assert_eq!(sentence("done."), "Done.");
        assert_eq!(sentence(""), "");
        assert_eq!(sentence("no such key\nstack traceback:"), "No such key.");
    }
}
