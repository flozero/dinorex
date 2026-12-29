//! Links under the pointer.

use std::path::PathBuf;
use std::sync::Arc;

use dinorex_term::{Frame, Link, Position, Target};
use dinorex_ui::{Access, Settings};
use gpui::{AppContext, ClipboardItem, Context, Task, Window};

use crate::drawing::LinkCells;
use crate::prompt::Prompt;
use crate::runnable::could_run;
use crate::view::{TerminalEvent, TerminalView};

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
    /// The search under the pointer. A new one takes its place, which stops it.
    hovering: Option<Task<()>>,
    /// The same for what the user asked for: to open a link, a menu or a preview.
    pub asked: Option<Task<()>>,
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
        self.hovering = None;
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
    /// Looks for a link without blocking the window, as long as the task is kept.
    pub(crate) fn find_link(
        &mut self,
        at: Position,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, Option<Link>, &mut Context<Self>) + 'static,
    ) -> Task<()> {
        let spot = self.terminal.spot(at);
        let files = self.files();
        let search = cx.background_spawn(async move {
            let spot = spot.await?;
            match files {
                Some(files) => files.look(|files| spot.link(Some(files))).await,
                None => spot.link(None),
            }
        });
        cx.spawn(async move |view, cx| {
            let link = search.await;
            let _ = view.update(cx, |view, cx| done(view, link, cx));
        })
    }

    /// Finds every link on screen, for [`TerminalEvent::Preview`]. The first one to show is the
    /// one under the pointer.
    pub fn preview_links(&mut self, window: &Window, cx: &mut Context<Self>) {
        let (spots, files) = (self.terminal.spots(), self.files());
        let search = cx.background_spawn(async move {
            let mut links = Vec::new();
            for spot in spots.await {
                links.extend(match &files {
                    Some(files) => files.look(|files| spot.links(Some(files))).await,
                    None => spot.links(None),
                });
            }
            links
        });
        let at = self.position(window.mouse_position());
        self.links.asked = Some(cx.spawn(async move |view, cx| {
            let links = search.await;
            let _ = view.update(cx, |_, cx| cx.emit(preview(links, at)));
        }));
    }

    /// Shows the link here once it is found.
    pub(crate) fn look_for_link(&mut self, at: Position, cx: &mut Context<Self>) {
        let seen = self.links.seen.clone();
        let search = self.find_link(at, cx, move |view, link, cx| {
            view.links.found(at, &seen, link);
            cx.notify();
        });
        self.links.hovering = Some(search);
    }

    /// Opens the link that was pressed, if it is the one under the pointer now.
    pub(crate) fn release_link(&mut self, at: Position, preview: bool, cx: &mut Context<Self>) {
        let Some(pressed) = self.links.pressed.take() else {
            return;
        };
        let search = self.find_link(at, cx, move |view, link, cx| {
            match link.filter(|link| link.target == pressed.target) {
                Some(link) if preview && !is_app(&link.target) => {
                    cx.emit(TerminalEvent::Preview(vec![link.target], 0))
                }
                Some(link) => view.follow_link(link, cx),
                None => {}
            }
        });
        self.links.asked = Some(search);
    }

    fn follow_link(&mut self, link: Link, cx: &mut Context<Self>) {
        match &link.target {
            Target::File { path, .. } if self.is_elsewhere() => {
                cx.emit(TerminalEvent::OpenElsewhere(path.clone()))
            }
            _ => self.follow_local(link, cx),
        }
    }

    fn follow_local(&mut self, link: Link, cx: &mut Context<Self>) {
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
        if self.question.is_some() {
            return;
        }
        if let Some(scheme) = link.target.app_scheme() {
            let settings = Settings::get(cx);
            match settings.app_links {
                Access::Never => return cx.emit(TerminalEvent::LinkRefused(scheme)),
                Access::Ask if !settings.trusts_links(&scheme) => {
                    return self.ask(Prompt::App(link.target, scheme), cx);
                }
                _ => {}
            }
        }
        if runs {
            self.ask(Prompt::Program(link.target), cx);
        } else if link.is_misleading() {
            self.ask(Prompt::Link(link.target), cx);
        } else {
            cx.emit(TerminalEvent::Open(link.target));
        }
    }

    /// Opens a file of this computer, after a question if it could run.
    pub fn open_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let link = Link {
            text: path.to_string_lossy().into_owned(),
            target: Target::File {
                path,
                line: None,
                column: None,
            },
            spans: Vec::new(),
        };
        self.follow_local(link, cx);
    }

    /// Previews the link of the last [`TerminalEvent::Menu`].
    pub fn preview_link(&mut self, cx: &mut Context<Self>) {
        if let Some(link) = &self.links.menu
            && !is_app(&link.target)
        {
            cx.emit(TerminalEvent::Preview(vec![link.target.clone()], 0));
        }
    }

    /// The link of the last [`TerminalEvent::Menu`].
    pub fn menu_link(&self) -> Option<&Target> {
        Some(&self.links.menu.as_ref()?.target)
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

/// It has nothing to show: it only starts another app.
fn is_app(target: &Target) -> bool {
    matches!(target, Target::App(_))
}

fn preview(mut links: Vec<Link>, at: Option<Position>) -> TerminalEvent {
    let is_under = |link: &Link| {
        let mut spans = link.spans.iter();
        at.map(cell).is_some_and(|(column, row)| {
            spans.any(|span| {
                let columns = i64::from(span.columns.start)..i64::from(span.columns.end);
                i64::from(span.row) == row && columns.contains(&column)
            })
        })
    };
    links.retain(|link| !is_app(&link.target));
    let wanted = links.iter().find(|link| is_under(link));
    let wanted = wanted.map(|link| link.target.clone());
    let mut targets: Vec<Target> = Vec::new();
    for link in links {
        if !targets.contains(&link.target) {
            targets.push(link.target);
        }
    }
    let first = targets
        .iter()
        .position(|target| Some(target) == wanted.as_ref());
    TerminalEvent::Preview(targets, first.unwrap_or(0))
}

pub fn target_text(target: &Target) -> String {
    match target {
        Target::Address(address) | Target::App(address) => address.clone(),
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
