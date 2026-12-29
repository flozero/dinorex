//! Files of this computer, copied into a folder of the server.

use super::{Place, copies, name_of};
use crate::actions::Args;
use crate::failure;
use crate::workspace::Workspace;
use gpui::{App, ClipboardEntry, ClipboardItem, Context, ExternalPaths, PathPromptOptions, Window};
use rex_client::Error;
use std::path::{Path, PathBuf};

/// What a copy of these is called.
pub fn title(verb: &str, count: usize, first: Option<&Path>) -> String {
    match (count, first) {
        (1, Some(path)) => format!("{verb} {}", name_of(&path.to_string_lossy())),
        (1, None) => format!("{verb} a File"),
        _ => format!("{verb} {count} Files"),
    }
}

/// The files that the user chooses in the dialog of the desktop. `None` when it is closed.
pub fn choose(
    label: &'static str,
    cx: &mut Context<Workspace>,
) -> impl AsyncFnOnce(&mut gpui::AsyncApp) -> Option<Vec<PathBuf>> + use<> {
    let paths = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: true,
        prompt: Some(label.into()),
    });
    async move |cx| match paths.await {
        Ok(Ok(paths)) => paths,
        Ok(Err(error)) => {
            eprintln!("dinorex: the file dialog does not open: {error}");
            cx.update(|cx| failure::say("The file dialog does not open.", cx));
            None
        }
        Err(_) => None,
    }
}

/// Upload Files: into the folder of the pane.
pub fn upload(w: &mut Workspace, _: &Args, _: &mut Window, cx: &mut Context<Workspace>) {
    let Some(place) = Place::current(w, cx) else {
        return;
    };
    let choose = choose("Upload", cx);
    cx.spawn(async move |workspace, cx| {
        let Some(paths) = choose(cx).await else {
            return;
        };
        // It fails only when the window has closed.
        let _ = workspace.update(cx, |workspace, cx| workspace.upload(&place, paths, cx));
    })
    .detach();
}

/// Files that were chosen, as if they were dropped.
pub fn as_item(paths: Vec<PathBuf>) -> ClipboardItem {
    ClipboardItem {
        entries: vec![ClipboardEntry::ExternalPaths(ExternalPaths(paths.into()))],
    }
}

impl Workspace {
    pub fn upload(&mut self, place: &Place, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let core = self.core().read(cx);
        // A file browser takes them itself, and then shows them.
        let is_browser = core.state().session(&place.session).is_some_and(|session| {
            let block = session.block(&place.block);
            block.is_some_and(|block| block.flavor == crate::core::kinds::BROWSER)
        });
        if is_browser && let Some(terminal) = place.terminal(self, cx) {
            let item = as_item(paths);
            return terminal.update(cx, |terminal, cx| terminal.drop_item(item, None, cx));
        }
        let Some(folder) = core.folder(&place.block) else {
            return failure::say("Nobody knows the folder of this pane.", cx);
        };
        let given: Vec<_> = paths.iter().map(PathBuf::as_path).collect();
        let copy = core.rex().upload(&place.session, &given, &folder);
        let title = title("Uploading", paths.len(), given.first().copied());
        copies::follow(title, Some(place.block.clone()), copy.control(), cx);
        cx.spawn(async move |_, cx| match copy.await {
            Ok(_) | Err(Error::Cancelled) => {}
            Err(error) => cx.update(|cx: &mut App| {
                failure::tell_copy("Not Uploaded", &error, cx);
            }),
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_says_what_it_carries() {
        let photo = Some(Path::new("/a/photo.jpg"));
        assert_eq!(title("Uploading", 1, photo), "Uploading photo.jpg");
        assert_eq!(title("Uploading", 3, photo), "Uploading 3 Files");
        assert_eq!(title("Sending", 1, None), "Sending a File");
    }
}
