//! Quick Look: shows a file or a link over the window, without opening it.
//!
//! What comes from another machine is copied in memory only.

mod read;
mod svg;
mod view;

use crate::actions::Args;
use crate::calm::Calm;
use crate::failure;
use crate::files::{self, Place, name_of};
use crate::workspace::{Popup, Workspace};
use dinorex_term_view::Target;
use dinorex_ui::{Notice, NoticeKind};
use gpui::{
    App, AppContext, Context, Entity, FocusHandle, Focusable, KeyDownEvent, SharedString, Task,
    UniformListScrollHandle, Window,
};
use read::{Contents, Entry, Holds, LARGEST};
use rex_client::{FolderStatus, Rex, TransferControl};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How often the progress of a copy is drawn.
const STEP: Duration = Duration::from_millis(100);

enum Shown {
    /// With how far it is, from 0 to 100, when that is known.
    Reading(Option<u8>),
    Ready(Contents),
    /// Why there is nothing to see.
    Failed(SharedString),
}

pub struct QuickLook {
    workspace: Entity<Workspace>,
    rex: Rex,
    place: Place,
    is_here: bool,
    items: Vec<Target>,
    at: usize,
    shown: Shown,
    /// The copy on its way from another machine.
    copy: Option<TransferControl>,
    reading: Option<Task<()>>,
    focus: FocusHandle,
    calm: Calm,
    /// From 0 to 1 while it opens, set by the window.
    pub visible: f32,
    scroll: UniformListScrollHandle,
}

impl Drop for QuickLook {
    fn drop(&mut self) {
        if let Some(copy) = &self.copy {
            copy.cancel();
        }
    }
}

impl QuickLook {
    fn new(
        workspace: Entity<Workspace>,
        rex: Rex,
        place: Place,
        items: Vec<Target>,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let is_here = rex.shares_files_with(&place.session, &place.block);
        let mut this = Self {
            workspace,
            rex,
            place,
            is_here,
            items,
            at,
            shown: Shown::Reading(None),
            copy: None,
            reading: None,
            focus: cx.focus_handle(),
            calm: Calm::default(),
            visible: 0.,
            scroll: UniformListScrollHandle::new(),
        };
        this.read(window, cx);
        this
    }

    /// The keys typed before the user can see it are for the terminal.
    fn take_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.workspace.read(cx).is_looking() {
            self.calm.begin();
            self.focus.focus(window, cx);
        }
    }

    fn item(&self) -> &Target {
        &self.items[self.at]
    }

    fn title(&self) -> SharedString {
        match self.item() {
            Target::Address(address) | Target::App(address) => address.clone().into(),
            Target::File { path, .. } => name_of(&path.to_string_lossy()),
        }
    }

    /// Goes to the next one, or to the one before.
    fn step(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.items.len();
        if count < 2 {
            return;
        }
        self.at = match forward {
            true => (self.at + 1) % count,
            false => (self.at + count - 1) % count,
        };
        self.read(window, cx);
        cx.notify();
    }

    fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(copy) = self.copy.take() {
            copy.cancel();
        }
        self.show(Shown::Reading(None), window);
        self.scroll = UniformListScrollHandle::new();
        self.reading = match self.item().clone() {
            Target::Address(_) | Target::App(_) => None,
            Target::File { path, .. } if self.is_here => Some(self.read_here(path, window, cx)),
            Target::File { path, .. } => Some(self.read_there(path, window, cx)),
        };
    }

    fn show(&mut self, shown: Shown, window: &mut Window) {
        let before = std::mem::replace(&mut self.shown, shown);
        if let Shown::Ready(Contents {
            holds: Holds::Picture { data, .. },
            ..
        }) = before
        {
            // It fails when it was never drawn.
            let _ = window.drop_image(data);
        }
    }

    fn read_here(&self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        let svg = cx.svg_renderer();
        let read = cx.background_spawn(async move { read::of_path(&path, svg) });
        cx.spawn_in(window, async move |look, cx| {
            let read = read.await;
            let _ = look.update_in(cx, |look, window, cx| look.take(read, window, cx));
        })
    }

    fn read_there(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let text = path.to_string_lossy().into_owned();
        let Place { session, block } = &self.place;
        let folder = self.rex.list_folder(session, block, &text, "");
        let copy = self.rex.read_file(session, &text, LARGEST);
        let control = copy.control();
        self.copy = Some(control.clone());
        let svg = cx.svg_renderer();
        cx.spawn_in(window, async move |look, cx| {
            let follow = cx.spawn({
                let look = look.clone();
                async move |cx| {
                    let mut control = control;
                    while let Some(progress) = control.changed().await {
                        let percent = progress.fraction().map(|done| (done * 100.) as u8);
                        let told = look.update(cx, |look, cx| {
                            if let Shown::Reading(before) = &mut look.shown {
                                *before = percent;
                                cx.notify();
                            }
                        });
                        if told.is_err() {
                            return;
                        }
                        cx.background_executor().timer(STEP).await;
                    }
                }
            });
            // Only a terminal can list a folder: a refusal says nothing about the file.
            let folder = folder.await.ok();
            let read = match folder.filter(|folder| folder.status == FolderStatus::Ok) {
                Some(folder) => {
                    let entries = folder.entries.into_iter().map(|entry| Entry {
                        name: entry.name.into(),
                        is_folder: !entry.file,
                    });
                    Ok(read::of_folder(entries.collect()))
                }
                None => match copy.await {
                    Ok(bytes) => {
                        let length = bytes.len() as u64;
                        let read = async move { read::of_bytes(&path, bytes.into(), length, svg) };
                        Ok(cx.background_spawn(read).await)
                    }
                    Err(error) => Err(failure::sentence(&error)),
                },
            };
            drop(follow);
            let _ = look.update_in(cx, |look, window, cx| look.take(read, window, cx));
        })
    }

    fn take(
        &mut self,
        read: Result<Contents, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = match read {
            Ok(contents) => Shown::Ready(contents),
            Err(why) => Shown::Failed(why.into()),
        };
        self.show(shown, window);
        self.copy = None;
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let was_calm = self.calm.key();
        let keystroke = &event.keystroke;
        if keystroke.modifiers.control || keystroke.modifiers.alt || keystroke.modifiers.platform {
            return;
        }
        match keystroke.key.as_str() {
            "right" | "l" | "n" => self.step(true, window, cx),
            "left" | "h" | "p" => self.step(false, window, cx),
            "down" | "j" => self.scroll_by(1., cx),
            "up" | "k" => self.scroll_by(-1., cx),
            "pagedown" => self.scroll_by(view::PAGE, cx),
            "pageup" => self.scroll_by(-view::PAGE, cx),
            // The key that opened it can still be down.
            "enter" if was_calm && !event.is_held => self.open(window, cx),
            "escape" | "space" if !event.is_held => self.close(window, cx),
            _ => {}
        }
        cx.stop_propagation();
    }

    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.workspace
            .update(cx, |workspace, cx| workspace.close_popup(window, cx));
    }

    /// Opens it with the app that the desktop has for it.
    fn open(&self, window: &mut Window, cx: &mut Context<Self>) {
        let (place, item) = (self.place.clone(), self.item().clone());
        self.close(window, cx);
        self.workspace.update(cx, |workspace, cx| match item {
            Target::Address(address) | Target::App(address) => {
                workspace.open_address(&place, &address, cx)
            }
            Target::File { path, .. } => workspace.open_in_app(&place, &path, cx),
        });
    }
}

/// The action: what the file browser has under its cursor, else every link on screen.
pub fn toggle(w: &mut Workspace, _: &Args, window: &mut Window, cx: &mut Context<Workspace>) {
    if w.is_looking() {
        return w.close_popup(window, cx);
    }
    let Some(place) = Place::current(w, cx) else {
        return;
    };
    if !files::is_browser(w, cx) {
        if let Some(terminal) = w.terminal(cx) {
            terminal.update(cx, |terminal, cx| terminal.preview_links(window, cx));
        }
        return;
    }
    let selected = files::selected(w, &place, cx);
    cx.spawn_in(window, async move |workspace, cx| {
        let path = selected.await.and_then(|item| item.path);
        // It fails only when the window has closed.
        let _ = workspace.update_in(cx, |workspace, window, cx| match path {
            Some(path) if workspace.is_typing_in(&place, window, cx) => {
                workspace.look_at_path(&place, path, window, cx)
            }
            Some(_) => {}
            None => nothing_to_see(cx),
        });
    })
    .detach();
}

fn nothing_to_see(cx: &mut App) {
    let notice = Notice::new(NoticeKind::Info, "Nothing to Preview");
    let detail = "There is no file or link on this screen.";
    crate::shell::notify(notice.detail(detail).about("quick-look"), cx);
}

impl Workspace {
    pub fn is_looking(&self) -> bool {
        let popup = self.popup().filter(|open| !open.closing);
        popup.is_some_and(|open| matches!(open.popup, Popup::Look(_)))
    }

    /// Whether the keys go to this pane. Quick Look can come late: it must not take the keyboard
    /// from what the user does by then.
    pub fn is_typing_in(&self, place: &Place, window: &Window, cx: &App) -> bool {
        let terminal = place.terminal(self, cx);
        !self.is_asking()
            && terminal.is_some_and(|terminal| terminal.focus_handle(cx).is_focused(window))
    }

    pub fn look_at_path(
        &mut self,
        place: &Place,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let file = Target::File {
            path: Path::new(&path).to_owned(),
            line: None,
            column: None,
        };
        self.look(place.clone(), vec![file], 0, window, cx);
    }

    /// Shows these, from the one with this number.
    pub fn look(
        &mut self,
        place: Place,
        items: Vec<Target>,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if items.is_empty() {
            return nothing_to_see(cx);
        }
        let workspace = cx.entity();
        let rex = self.core().read(cx).rex().clone();
        let look = cx.new(|cx| QuickLook::new(workspace, rex, place, items, at, window, cx));
        self.open_popup(Popup::Look(look), cx);
    }
}
