//! What a launch of dinorex asks of the app that already runs. The socket is open to any program of
//! the user, so there is a fixed list of requests, and none of them runs a command.

use crate::shell::Shell;
use crate::{quick_terminal, windows};
use gpui::App;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Request {
    /// Shows the window used last.
    #[default]
    Show,
    /// The same, with a new tab in this folder.
    OpenFolder(PathBuf),
    ToggleQuickTerminal,
    ToggleVisibility,
    Quit,
}

const QUICK_TERMINAL: &[u8] = b"quick-terminal";
const TOGGLE: &[u8] = b"toggle";
const QUIT: &[u8] = b"quit";

/// The longest message: a folder and a token.
pub const LONGEST: usize = 8 * 1024;
const LONGEST_TOKEN: usize = 256;

impl Request {
    pub fn answer(self, cx: &mut App) {
        match self {
            Self::Show => windows::show(cx),
            Self::OpenFolder(folder) => open_folder(folder, cx),
            Self::ToggleQuickTerminal => quick_terminal::toggle(cx),
            Self::ToggleVisibility => windows::toggle_visibility(cx),
            Self::Quit => cx.quit(),
        }
    }
}

fn open_folder(folder: PathBuf, cx: &mut App) {
    let window = windows::last_normal(cx).and_then(|window| window.downcast::<Shell>());
    let opened = window.map(|window| {
        window.update(cx, |shell, _, cx| {
            let workspace = &shell.workspace;
            workspace.update(cx, |workspace, cx| {
                workspace.open_folder(folder.clone(), cx)
            })
        })
    });
    if !matches!(opened, Some(Ok(()))) {
        // The next window opens it.
        let core = windows::core(cx);
        core.update(cx, |core, _| core.folder_to_open = Some(folder));
    }
    windows::show(cx);
}

/// What goes through the socket: the token on a line of its own, then the request.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub request: Request,
    /// The desktop gives it to a program that the user has just started. It lets a window of the
    /// app come in front.
    pub token: Option<String>,
}

impl Message {
    pub fn new(request: Request) -> Self {
        let token = std::env::var("XDG_ACTIVATION_TOKEN").ok();
        Self {
            request,
            token: token.filter(|token| is_token(token)),
        }
    }

    pub fn write(&self) -> Vec<u8> {
        let request = match &self.request {
            Request::Show => b"",
            Request::OpenFolder(folder) => folder.as_os_str().as_bytes(),
            Request::ToggleQuickTerminal => QUICK_TERMINAL,
            Request::ToggleVisibility => TOGGLE,
            Request::Quit => QUIT,
        };
        let token = self.token.as_deref().unwrap_or_default();
        [token.as_bytes(), b"\n", request].concat()
    }

    /// `None` for anything else than what [`Self::write`] makes.
    pub fn read(message: &[u8]) -> Option<Self> {
        let end = message.iter().position(|byte| *byte == b'\n')?;
        let token = std::str::from_utf8(&message[..end]).ok()?;
        let request = match &message[end + 1..] {
            b"" => Request::Show,
            QUICK_TERMINAL => Request::ToggleQuickTerminal,
            TOGGLE => Request::ToggleVisibility,
            QUIT => Request::Quit,
            folder if folder.starts_with(b"/") => {
                Request::OpenFolder(OsStr::from_bytes(folder).into())
            }
            _ => return None,
        };
        let token = match token {
            "" => None,
            token if is_token(token) => Some(token.to_owned()),
            _ => return None,
        };
        Some(Self { request, token })
    }
}

fn is_token(token: &str) -> bool {
    let is_short = !token.is_empty() && token.len() <= LONGEST_TOKEN;
    is_short && token.bytes().all(|byte| byte.is_ascii_graphic())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_request_goes_through_the_socket() {
        let requests = [
            Request::Show,
            Request::OpenFolder("/tmp/a\nb".into()),
            Request::ToggleQuickTerminal,
            Request::ToggleVisibility,
            Request::Quit,
        ];
        for request in requests {
            for token in [None, Some("a-token_1".to_owned())] {
                let message = Message {
                    request: request.clone(),
                    token,
                };
                assert_eq!(Message::read(&message.write()), Some(message));
            }
        }
    }

    #[test]
    fn nothing_else_is_understood() {
        let long = format!("{}\n", "a".repeat(LONGEST_TOKEN + 1));
        for message in ["", "quick-terminal", "\nrm", "\nfolder", "a b\n", &long] {
            assert_eq!(Message::read(message.as_bytes()), None, "{message:?}");
        }
    }
}
