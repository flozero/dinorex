//! Opens files and folders: in a pane, or with the app that the desktop has for them.

use super::{Place, name_of};
use crate::failure;
use crate::shell::notify;
use crate::workspace::Workspace;
use dinorex_term_view::could_run;
use dinorex_ui::{Notice, NoticeKind};
use gpui::{App, AppContext, Context, SharedString};
use rex_client::{Direction, Error};
use serde_json::json;
use std::path::{Path, PathBuf};

impl Workspace {
    /// Opens a file or a folder of the machine of this block in a pane beside it. The server says
    /// which type of block shows it.
    pub fn open_in_pane(&mut self, place: &Place, path: &str, cx: &mut Context<Self>) {
        let toward = self.best_side_of(&place.session, &place.block, cx);
        let (direction, _) = crate::workspace::side(toward);
        let direction = match direction {
            Direction::Horizontal => "horizontal",
            Direction::Vertical => "vertical",
        };
        let (rex, place) = (self.core().read(cx).rex().clone(), place.clone());
        let path = path.to_owned();
        let open = async move |kind| {
            let args = json!({
                "session_id": place.session, "opener": place.block, "direction": direction,
                "items": [{"kind": kind, "path": path}],
            });
            rex.call("session.open_items", args).await
        };
        cx.spawn(async move |_, cx| {
            let Err(error) = open("file").await else {
                return;
            };
            // The server wants to be told that it is a folder.
            if !is_no_file(&error) || open("directory").await.is_err() {
                cx.update(|cx| failure::tell(&error, cx));
            }
        })
        .detach();
    }

    /// Opens a file with the app that the desktop has for it. A copy comes first when it is on
    /// another machine. A folder there opens in a pane: it can be of any size.
    pub fn open_in_app(&mut self, place: &Place, path: &Path, cx: &mut Context<Self>) {
        if place.is_here(self, cx) {
            return self.open_here(place, path.to_owned(), cx);
        }
        let rex = self.core().read(cx).rex();
        // Reading nothing of it tells what it is, also where the block cannot list folders.
        let look = rex.read_file(&place.session, &path.to_string_lossy(), 0);
        let (place, path) = (place.clone(), path.to_owned());
        cx.spawn(async move |workspace, cx| {
            let bring = match look.await {
                // It is larger than nothing.
                Ok(_) | Err(Error::Unable(_)) => workspace.update(cx, |workspace, cx| {
                    workspace.bring_to_open(&place, &path, cx)
                }),
                Err(error) if is_no_file(&error) => {
                    let path = path.to_string_lossy();
                    // It fails only when the window has closed.
                    let _ = workspace.update(cx, |workspace, cx| {
                        workspace.open_in_pane(&place, &path, cx)
                    });
                    return;
                }
                Err(error) => {
                    return cx.update(|cx| failure::tell_copy("Not Opened", &error, cx));
                }
            };
            let Ok(bring) = bring else { return };
            let Some(copy) = bring(cx).await else { return };
            let open = |workspace: &mut Workspace, cx: &mut Context<Workspace>| {
                workspace.open_here(&place, copy.clone(), cx)
            };
            if workspace.update(cx, open).is_err() {
                cx.update(|cx| open_without_pane(copy, cx));
            }
        })
        .detach();
    }

    /// Opens a file of this computer. The pane asks first when it could run something.
    fn open_here(&mut self, place: &Place, path: PathBuf, cx: &mut Context<Self>) {
        let is_shown = self.is_on_screen(&place.session, &place.block, cx);
        let terminal = place.terminal(self, cx).filter(|_| is_shown);
        match terminal.filter(|terminal| !terminal.read(cx).is_asking()) {
            Some(terminal) => terminal.update(cx, |terminal, cx| terminal.open_file(path, cx)),
            None => open_without_pane(path, cx),
        }
    }
}

/// Opens a link such as `ssh://…` with the app that the desktop has for it. Without one the
/// desktop would try its browser, or do nothing.
pub fn open_app_link(address: String, cx: &mut App) {
    let scheme = address.split(':').next().unwrap_or_default();
    let scheme = scheme.to_ascii_lowercase();
    let kind = format!("x-scheme-handler/{scheme}");
    let ask = cx.background_spawn(async move {
        let mut ask = std::process::Command::new("xdg-mime");
        ask.args(["query", "default", &kind]).output()
    });
    cx.spawn(async move |cx| {
        let answer = ask.await;
        cx.update(|cx| match answer {
            Ok(answer) if answer.status.success() && answer.stdout.trim_ascii().is_empty() => {
                let notice = Notice::new(NoticeKind::Warning, "Link Not Opened")
                    .detail(format!("No app opens {scheme} links on this computer."));
                notify(notice, cx);
            }
            // Without the tool nobody knows: the desktop tries.
            _ => cx.open_url(&address),
        });
    })
    .detach();
}

/// The server says so when it is asked for the content of a folder.
fn is_no_file(error: &Error) -> bool {
    error.code() == Some("bad_request")
}

/// The pane has closed, or it is hidden: a notice says where the file is, and asks.
fn open_without_pane(path: PathBuf, cx: &mut App) {
    cx.spawn(async move |cx| {
        let check = path.clone();
        let runs = cx.background_spawn(async move { could_run(&check) });
        let runs = runs.await;
        cx.update(|cx| {
            let name = name_of(&path.to_string_lossy());
            let place = SharedString::from(path.to_string_lossy().replace(char::is_control, " "));
            let notice = match runs {
                true => Notice::new(NoticeKind::Warning, format!("{name} Could Run Commands"))
                    .button("Open Anyway", move |_, cx| cx.open_with_system(&path)),
                false => {
                    cx.open_with_system(&path);
                    Notice::new(NoticeKind::Done, format!("Opened {name}"))
                        .button("Show", move |_, cx| cx.reveal_path(&path))
                }
            };
            notify(notice.detail(place), cx);
        });
    })
    .detach();
}
