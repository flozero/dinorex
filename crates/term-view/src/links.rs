//! Links under the pointer.

use std::path::Path;
use std::sync::Arc;

use dinorex_term::{Frame, Link, Position, Target};
use gpui::{AppContext, ClipboardItem, Context};

use crate::drawing::LinkCells;
use crate::prompt::Prompt;
use crate::runnable::could_run;
use crate::view::{TerminalEvent, TerminalView};

/// Programs that show the files of another machine.
const ELSEWHERE: [&str; 7] = [
    "ssh",
    "mosh-client",
    "telnet",
    "docker",
    "podman",
    "kubectl",
    "nc",
];

#[derive(Default)]
pub struct Links {
    /// The pointer, while the key of links is down.
    at: Option<Position>,
    /// What was on screen when we last looked for a link there.
    seen: Arc<Frame>,
    shown: Option<Link>,
    pressed: Option<Link>,
    /// The one of the last menu.
    pub menu: Option<Link>,
}

/// What to do after the pointer moved.
pub enum Pointed {
    Same,
    /// The link that was shown is gone.
    Nothing,
    Look(Position),
}

fn cell(at: Position) -> (i64, i64) {
    (at.x.floor() as i64, at.y.floor() as i64)
}

impl Links {
    pub fn point(&mut self, at: Option<Position>, frame: &Arc<Frame>) -> Pointed {
        let before = std::mem::replace(&mut self.at, at);
        match at {
            Some(at) if before.map(cell) == Some(cell(at)) => Pointed::Same,
            Some(at) => {
                self.seen = frame.clone();
                Pointed::Look(at)
            }
            None if self.shown.take().is_some() => Pointed::Nothing,
            None => Pointed::Same,
        }
    }

    /// The answer for a place in a frame. It counts only if both are still the same.
    pub fn found(&mut self, at: Position, seen: &Arc<Frame>, link: Option<Link>) {
        if self.at.map(cell) == Some(cell(at)) && Arc::ptr_eq(seen, &self.seen) {
            self.shown = link;
        }
    }

    /// Hides the link when the text under it moved or changed. Returns where to look again.
    pub fn frame_changed(&mut self, frame: &Arc<Frame>) -> Option<Position> {
        let at = self.at?;
        let mut rows = vec![(at.y + f64::from(frame.scroll.shift())).floor() as i32];
        for span in self.shown.iter().flat_map(|link| &link.spans) {
            rows.push(span.row);
        }
        let line = |frame: &Frame, row: i32| frame.lines.get(row as usize).cloned();
        let same = |row: &i32| line(&self.seen, *row) == line(frame, *row);
        if self.seen.scroll.top == frame.scroll.top && rows.iter().all(same) {
            return None;
        }
        self.seen = frame.clone();
        self.shown = None;
        Some(at)
    }

    pub fn forget(&mut self) {
        (self.at, self.shown, self.pressed) = (None, None, None);
    }

    pub fn is_shown(&self) -> bool {
        self.shown.is_some()
    }

    pub fn underlined(&self) -> LinkCells {
        let spans = self.shown.iter().flat_map(|link| &link.spans);
        spans.map(|span| (span.row, span.columns.clone())).collect()
    }

    /// Takes the press if a link is shown.
    pub fn press(&mut self) -> bool {
        self.pressed = self.shown.clone();
        self.pressed.is_some()
    }

    pub fn is_pressed(&self) -> bool {
        self.pressed.is_some()
    }
}

impl TerminalView {
    /// Looks for a link without blocking the window.
    pub(crate) fn find_link(
        &self,
        at: Position,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, Option<Link>, &mut Context<Self>) + 'static,
    ) {
        let spot = self.terminal.spot(at);
        let folder = self.folder();
        let search = cx.background_spawn(async move { spot.await?.link(folder.as_deref()) });
        cx.spawn(async move |view, cx| {
            let link = search.await;
            let _ = view.update(cx, |view, cx| done(view, link, cx));
        })
        .detach();
    }

    /// Where the names of files start. `None` when they are not on this machine.
    fn folder(&self) -> Option<Arc<Path>> {
        let state = self.rex.state();
        let status = state.blocks.get(&self.block);
        let process = status.and_then(|status| status.process.as_ref());
        if process.is_some_and(|process| ELSEWHERE.contains(&process.name.as_str())) {
            return None;
        }
        // Not every shell says its folder, but the server knows the one of the program.
        let of_process = || process.and_then(|process| process.cwd.as_deref());
        self.frame
            .folder
            .clone()
            .or_else(|| of_process().map(|folder| Path::new(folder).into()))
    }

    /// Shows the link here once it is found.
    pub(crate) fn look_for_link(&self, at: Position, cx: &mut Context<Self>) {
        let seen = self.links.seen.clone();
        self.find_link(at, cx, move |view, link, cx| {
            view.links.found(at, &seen, link);
            cx.notify();
        });
    }

    /// Opens the link that was pressed, if it is the one under the pointer now.
    pub(crate) fn release_link(&mut self, at: Position, cx: &mut Context<Self>) {
        let Some(pressed) = self.links.pressed.take() else {
            return;
        };
        self.find_link(at, cx, move |view, link, cx| {
            if let Some(link) = link.filter(|link| link.target == pressed.target) {
                view.follow_link(link, cx);
            }
        });
    }

    fn follow_link(&mut self, link: Link, cx: &mut Context<Self>) {
        let Target::File { path, .. } = &link.target else {
            return self.open_or_ask(link, false, cx);
        };
        let path = path.clone();
        let check = cx.background_spawn(async move { could_run(&path) });
        cx.spawn(async move |view, cx| {
            let runs = check.await;
            let _ = view.update(cx, |view, cx| view.open_or_ask(link, runs, cx));
        })
        .detach();
    }

    fn open_or_ask(&mut self, link: Link, runs: bool, cx: &mut Context<Self>) {
        // Another question is there: this one would take its answer.
        if self.prompt.is_some() {
            return;
        }
        if runs {
            self.prompt = Some(Prompt::Program(link.target));
        } else if link.is_misleading() {
            self.prompt = Some(Prompt::Link(link.target));
        } else {
            cx.emit(TerminalEvent::Open(link.target));
        }
        cx.notify();
    }

    /// Copies the link of the last [`TerminalEvent::Menu`].
    pub fn copy_link(&mut self, cx: &mut Context<Self>) {
        if let Some(link) = &self.links.menu {
            cx.write_to_clipboard(ClipboardItem::new_string(target_text(&link.target)));
        }
    }

    /// Shows its file in the file manager.
    pub fn reveal_link(&mut self, cx: &mut Context<Self>) {
        let target = self.links.menu.as_ref().map(|link| &link.target);
        if let Some(Target::File { path, .. }) = target {
            cx.reveal_path(path);
        }
    }

    /// Opens it, and asks first if it is not the one that the text shows, or if it could run.
    pub fn open_link(&mut self, cx: &mut Context<Self>) {
        if let Some(link) = self.links.menu.clone() {
            self.follow_link(link, cx);
        }
    }
}

pub fn target_text(target: &Target) -> String {
    match target {
        Target::Address(address) => address.clone(),
        Target::File { path, .. } => path.to_string_lossy().into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(address: &str) -> Link {
        Link {
            target: Target::Address(address.to_string()),
            text: address.to_string(),
            spans: Vec::new(),
        }
    }

    const HERE: Position = Position { x: 1.2, y: 3.4 };

    #[test]
    fn a_cell_is_looked_at_once() {
        let frame = Arc::default();
        let mut links = Links::default();
        let looked = links.point(Some(HERE), &frame);
        assert!(matches!(looked, Pointed::Look(_)));
        let same = Position { x: 1.9, y: 3.0 };
        assert!(matches!(links.point(Some(same), &frame), Pointed::Same));
        links.found(same, &frame, Some(link("a")));
        assert!(links.is_shown());
        assert!(matches!(links.point(None, &frame), Pointed::Nothing));
        assert!(!links.is_shown());
    }

    #[test]
    fn a_late_answer_is_dropped() {
        let frame = Arc::default();
        let mut links = Links::default();
        links.point(Some(HERE), &frame);
        links.point(Some(Position { x: 9.0, y: 9.0 }), &frame);
        links.found(HERE, &frame, Some(link("a")));
        assert!(!links.is_shown());
        // The same place, but the text there is another one now.
        links.point(Some(HERE), &frame);
        let before = Arc::new(Frame::default());
        links.found(HERE, &before, Some(link("a")));
        assert!(!links.is_shown());
    }
}
