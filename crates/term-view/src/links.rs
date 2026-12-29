//! Links under the pointer.

use std::path::Path;
use std::sync::Arc;

use dinorex_term::{Frame, Link, Position, Target};
use gpui::{AppContext, ClipboardItem, Context};

use crate::drawing::LinkCells;
use crate::prompt::Prompt;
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
    /// The cell under the pointer while the key of links is down.
    cell: Option<(i64, i64)>,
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
    pub fn point(&mut self, at: Option<Position>) -> Pointed {
        let before = std::mem::replace(&mut self.cell, at.map(cell));
        match at {
            Some(_) if before == self.cell => Pointed::Same,
            Some(at) => Pointed::Look(at),
            None if self.shown.take().is_some() => Pointed::Nothing,
            None => Pointed::Same,
        }
    }

    /// The answer for a place. It counts only if the pointer is still there.
    pub fn found(&mut self, at: Position, link: Option<Link>) {
        if self.cell == Some(cell(at)) {
            self.shown = link;
        }
    }

    /// The text moved or changed: the link may be somewhere else.
    pub fn frame_changed(&mut self, frame: &Arc<Frame>) {
        let Some(link) = &self.shown else {
            return;
        };
        let on_screen = |row: i32| (0..frame.lines.len() as i32).contains(&row);
        if !link.spans.iter().any(|span| on_screen(span.row)) {
            self.shown = None;
        }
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

    /// The link to open: the pointer must still be on it.
    fn release(&mut self) -> Option<Link> {
        let pressed = self.pressed.take()?;
        (self.shown.as_ref() == Some(&pressed)).then_some(pressed)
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

    pub(crate) fn release_link(&mut self, cx: &mut Context<Self>) {
        let Some(link) = self.links.release() else {
            return;
        };
        if link.is_misleading() {
            self.prompt = Some(Prompt::Link(link.target));
            cx.notify();
        } else {
            cx.emit(TerminalEvent::Open(link.target));
        }
    }

    /// Copies the link of the last [`TerminalEvent::Menu`].
    pub fn copy_link(&mut self, cx: &mut Context<Self>) {
        if let Some(link) = &self.links.menu {
            cx.write_to_clipboard(ClipboardItem::new_string(target_text(&link.target)));
        }
    }

    /// Opens it, and asks first if it is not the one that the text shows.
    pub fn open_link(&mut self, cx: &mut Context<Self>) {
        self.links.shown = self.links.menu.clone();
        self.links.press();
        self.release_link(cx);
        self.links.shown = None;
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
        let mut links = Links::default();
        assert!(matches!(links.point(Some(HERE)), Pointed::Look(_)));
        let same = Position { x: 1.9, y: 3.0 };
        assert!(matches!(links.point(Some(same)), Pointed::Same));
        links.found(same, Some(link("a")));
        assert!(links.is_shown());
        assert!(matches!(links.point(None), Pointed::Nothing));
        assert!(!links.is_shown());
    }

    #[test]
    fn a_late_answer_is_dropped() {
        let mut links = Links::default();
        links.point(Some(HERE));
        links.point(Some(Position { x: 9.0, y: 9.0 }));
        links.found(HERE, Some(link("a")));
        assert!(!links.is_shown());
    }

    #[test]
    fn a_link_opens_when_it_is_released_on_itself() {
        let mut links = Links::default();
        assert!(!links.press());
        links.shown = Some(link("a"));
        assert!(links.press());
        assert_eq!(links.release(), Some(link("a")));
        links.press();
        links.shown = Some(link("b"));
        assert_eq!(links.release(), None);
    }
}
