//! What opens over the window with a search field: the command palette and its pages, the list of
//! sessions, the questions of scripts.
//!
//! # To add a page
//!
//! 1. Implement [`Content`] in a file of its own: `page` says what to show, and `choose` what an
//!    answer does.
//! 2. Add an action that opens it with [`Workspace::open_page`], marked `.opens_page()` in
//!    `actions/list.rs`. From the palette, the page then goes over the list of commands, and
//!    Escape goes back to it.
//!
//! The palette asks for `page` again each time that something changes, so a page follows the
//! state without doing anything.

mod arguments;
mod commands;
mod folder_page;
mod go_to;
mod host_list;
mod host_page;
mod insert_path;
mod key_page;
mod listing;
mod move_to;
mod questions;
pub mod recent_paths;
mod recorder;
mod rename;
mod sessions;
mod setting;
mod target;
mod view;

pub use arguments::Arguments;
pub use commands::{BlockActions, Commands};
pub use folder_page::GoToFolder;
pub use go_to::{GoTo, Scope};
#[cfg(test)]
pub use go_to::{activity_items, can_go};
pub use host_list::{AddHost, For, HostList};
pub use host_page::HostPage;
pub use insert_path::InsertPath;
pub use key_page::{ActionKeys, ActionList, bindings_of, origin};
pub use listing::{Listing, is_deceptive};
pub use move_to::{PaneToTab, TabToSession};
pub use recorder::{Heard, Recorder};
pub use rename::Rename;
pub use setting::SettingPage;
pub use view::layer;

use crate::actions::Call;
use crate::workspace::{Named, Workspace};
use dinorex_ui::Target;
use dinorex_ui::picker::{Kind, Move, Page, Picker, PickerEvent};
use gpui::{
    App, AppContext, Bounds, Context, Entity, Focusable, Pixels, SharedString, Subscription, Window,
};

/// A page: what it shows, and what an answer does.
pub trait Content {
    /// The id stays the same for the whole life of the page.
    fn page(&self, workspace: &Workspace, cx: &App) -> Page;

    /// When it is the first page.
    fn kind(&self) -> Kind {
        Kind::Palette
    }

    /// The typed text has changed.
    fn typed(&mut self, _text: &str, _: &mut Workspace, _: &mut Context<Workspace>) {}

    /// The user wants another part of the page.
    fn show_scope(&mut self, _scope: usize) {}

    /// The user is on this item, in a page that has `previews`.
    fn preview(&mut self, _item: &str, _: &mut Context<Workspace>) {}

    fn choose(
        &mut self,
        choice: Choice,
        workspace: &mut Workspace,
        cx: &mut Context<Workspace>,
    ) -> Then;

    /// The user has left the page without an answer.
    fn cancel(&mut self, _: &mut Context<Workspace>) {}
}

/// What the user has answered.
#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    Item(SharedString),
    /// The ticked items, where several can be chosen.
    Items(Vec<SharedString>),
    Text(SharedString),
    /// Another action than the main one, on this item.
    Action {
        action: SharedString,
        item: SharedString,
    },
}

type Do = Box<dyn FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>)>;

/// What happens after an answer.
pub enum Then {
    Stay,
    /// Closes everything, then does this.
    Do(Do),
    /// Runs an action. One that opens a page opens it over this one.
    Run(Call),
    Open(Box<dyn Content>),
    /// Goes to the page before, or closes when there is none.
    Back,
    /// Says why the answer is not taken.
    Refuse(SharedString),
    /// Waits for the keys of a new shortcut.
    Record(Box<Recorder>),
}

impl Then {
    pub fn act(
        act: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
    ) -> Self {
        Self::Do(Box::new(act))
    }

    pub fn close() -> Self {
        Self::act(|_, _, _| {})
    }
}

/// Where a small list opens. The others are always at the top of the window.
#[derive(Clone, Copy, Debug, Default)]
pub enum Place {
    #[default]
    UnderSessions,
    /// The cursor of a terminal, in the window.
    Cursor(Bounds<Pixels>),
}

/// The pages that are open in a window.
pub struct Palette {
    picker: Entity<Picker>,
    kind: Kind,
    place: Place,
    /// The ones of the picker, in the same order.
    pages: Vec<(SharedString, Box<dyn Content>)>,
    /// What was current when it opened: the commands are about it.
    about: Option<Named>,
    /// An answer is being acted on: a page that opens now goes over the others.
    answers: bool,
    /// It fades out, and takes no more keys.
    closing: bool,
    recorder: Option<Box<Recorder>>,
    _events: Subscription,
}

/// The buttons that open a list, to know where they are.
#[derive(Clone, Default)]
pub struct Openers {
    pub sessions: Target,
    pub commands: Target,
    pub activity: Target,
    /// The tab or the title under the pointer.
    pub card: Target,
}

impl Workspace {
    fn open_palette(&self) -> Option<&Palette> {
        self.palette.as_ref().filter(|palette| !palette.closing)
    }

    /// The picker on screen, with the id of the first page.
    pub fn picker(&self) -> Option<(&Entity<Picker>, &str)> {
        let palette = self.open_palette()?;
        let (id, _) = palette.pages.first()?;
        Some((&palette.picker, id))
    }

    /// Whether the picker on screen has opened on this page.
    pub fn is_picking(&self, page: &str) -> bool {
        self.picker().is_some_and(|(_, first)| first == page)
    }

    /// The name that the shortcuts of `init.lua` give to the list on screen, as in `palette/j`.
    pub fn list_mode(&self) -> Option<&'static str> {
        if self.activity_popup().is_some() {
            return Some("switcher");
        }
        let (_, first) = self.picker()?;
        Some(match first {
            sessions::ID | go_to::ID => "switcher",
            _ => "palette",
        })
    }

    /// Selects the next item of the list on screen, or the one before.
    pub fn step_list(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(popup) = self.activity_popup().cloned() {
            let by = if forward { Move::Down } else { Move::Up };
            return popup.update(cx, |popup, cx| popup.move_by(by, cx));
        }
        if let Some((picker, _)) = self.picker() {
            picker
                .clone()
                .update(cx, |picker, cx| picker.step(forward, cx));
        }
    }

    /// Shows a page again each time that this changes.
    pub fn follow_page<T: 'static>(
        &self,
        source: &Entity<T>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.observe_in(source, window, |this, _, window, cx| {
            this.follow_palette(window, cx)
        })
        .detach();
    }

    /// Opens a page, or closes it when it is open already.
    pub fn toggle_page(
        &mut self,
        content: impl Content + 'static,
        opener: Option<Target>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = content.page(self, cx).id;
        let is_answer = self.open_palette().is_some_and(|palette| palette.answers);
        if self.is_picking(&id) && !is_answer {
            return self.close_palette(window, cx);
        }
        self.open_page(content, window, cx);
        if let (Some(palette), Some(opener)) = (&self.palette, opener) {
            palette
                .picker
                .update(cx, |picker, _| picker.set_opener(opener));
        }
    }

    pub fn open_page(
        &mut self,
        content: impl Content + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_content(Box::new(content), Place::default(), window, cx);
    }

    /// Over the open pages when it is the answer to one of them, else in place of them.
    fn open_content(
        &mut self,
        content: Box<dyn Content>,
        place: Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = content.page(self, cx);
        if self.open_palette().is_some_and(|palette| palette.answers) {
            return self.add_page(page, content, window, cx);
        }
        self.cancel_pages(cx);
        self.stop_sequence(cx);
        let about = self.here(cx);
        self.close_popup(window, cx);
        self.close_activity_popup(window, cx);
        let (id, kind) = (page.id.clone(), content.kind());
        let picker = cx.new(|cx| Picker::new(kind, page, window, cx));
        self.palette = Some(Palette {
            _events: cx.subscribe_in(&picker, window, Self::picker_event),
            picker,
            kind,
            place,
            pages: vec![(id, content)],
            about,
            answers: false,
            closing: false,
            recorder: None,
        });
        cx.notify();
    }

    fn add_page(
        &mut self,
        page: Page,
        content: Box<dyn Content>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.forget_held_key();
        if let Some(palette) = &mut self.palette {
            palette.recorder = None;
            palette.pages.push((page.id.clone(), content));
            palette
                .picker
                .update(cx, |picker, cx| picker.open(page, window, cx));
        }
    }

    /// Takes a page away: what it asked has its answer.
    fn remove_page(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.forget_held_key();
        let Some(palette) = &mut self.palette else {
            return;
        };
        palette.pages.retain(|(other, _)| other != id);
        if palette.pages.is_empty() {
            return self.close_palette(window, cx);
        }
        let picker = palette.picker.clone();
        picker.update(cx, |picker, cx| picker.remove_page(id, window, cx));
        cx.notify();
    }

    fn cancel_pages(&mut self, cx: &mut Context<Self>) {
        if let Some(palette) = &mut self.palette {
            for (_, mut content) in std::mem::take(&mut palette.pages) {
                content.cancel(cx);
            }
        }
    }

    /// The keyboard goes back to the panes, unless a click has given it to something else.
    pub fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_pages(cx);
        let Some(palette) = &mut self.palette else {
            return;
        };
        let field = palette.picker.focus_handle(cx);
        let recorder = palette.recorder.take();
        let is_recording = recorder.is_some_and(|recorder| recorder.has_focus(window));
        let had_focus = is_recording || field.is_focused(window);
        // Only a small list fades out.
        match palette.kind {
            Kind::Popup => palette.closing = true,
            Kind::Palette | Kind::Switcher => self.palette = None,
        }
        if had_focus || window.focused(cx).is_none() {
            self.take_focus(window, cx);
        }
        cx.notify();
    }

    /// Shows the pages as they are now.
    pub fn follow_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(palette) = self.open_palette() else {
            return;
        };
        let picker = palette.picker.clone();
        let pages: Vec<_> = self.on_palette_target(cx, |this, cx| {
            let pages = this.palette.iter().flat_map(|palette| &palette.pages);
            pages.map(|(_, content)| content.page(this, cx)).collect()
        });
        picker.update(cx, |picker, cx| {
            for page in pages {
                picker.update_page(page, window, cx);
            }
        });
    }

    fn picker_event(
        &mut self,
        picker: &Entity<Picker>,
        event: &PickerEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // An event of a picker that was replaced a moment ago.
        if self
            .palette
            .as_ref()
            .is_none_or(|open| open.picker != *picker)
        {
            return;
        }
        match event.clone() {
            PickerEvent::Typed { page, text } => {
                self.with_content(&page, cx, |content, this, cx| {
                    content.typed(&text, this, cx)
                });
                self.follow_palette(window, cx);
            }
            PickerEvent::Scoped { page, scope } => {
                self.with_content(&page, cx, |content, _, _| content.show_scope(scope));
                self.follow_palette(window, cx);
            }
            PickerEvent::Chosen { page, item } => {
                self.choose(&page, Choice::Item(item), window, cx)
            }
            PickerEvent::Confirmed { page, items } => {
                self.choose(&page, Choice::Items(items), window, cx)
            }
            PickerEvent::Entered { page, text } => {
                self.choose(&page, Choice::Text(text), window, cx)
            }
            PickerEvent::Acted { page, item, action } => {
                self.choose(&page, Choice::Action { action, item }, window, cx)
            }
            PickerEvent::Cancelled { page } => {
                self.with_content(&page, cx, |content, _, cx| content.cancel(cx));
                if let Some(palette) = &mut self.palette {
                    palette.pages.retain(|(id, _)| *id != page);
                }
            }
            PickerEvent::Dismissed { .. } => self.close_palette(window, cx),
            PickerEvent::Previewed { page, item } => {
                self.with_content(&page, cx, |content, _, cx| content.preview(&item, cx));
            }
            PickerEvent::Refused { .. } => {}
        }
    }

    /// Lets a page change the workspace that has it.
    fn with_content<R>(
        &mut self,
        page: &str,
        cx: &mut Context<Self>,
        run: impl FnOnce(&mut Box<dyn Content>, &mut Self, &mut Context<Self>) -> R,
    ) -> Option<R> {
        let pages = &mut self.palette.as_mut()?.pages;
        let index = pages.iter().position(|(id, _)| id == page)?;
        let (id, mut content) = pages.remove(index);
        let result = self.on_palette_target(cx, |this, cx| run(&mut content, this, cx));
        if let Some(palette) = &mut self.palette {
            palette.pages.insert(index, (id, content));
        }
        Some(result)
    }

    fn choose(&mut self, page: &str, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        let choose = |content: &mut Box<dyn Content>, this: &mut Self, cx: &mut Context<Self>| {
            content.choose(choice, this, cx)
        };
        let Some(then) = self.with_content(page, cx, choose) else {
            return;
        };
        match then {
            Then::Stay => self.follow_palette(window, cx),
            Then::Do(act) => {
                self.answered(window, cx);
                act(self, window, cx);
            }
            Then::Run(call) => self.run_from_palette(&call, window, cx),
            Then::Open(content) => {
                let page = content.page(self, cx);
                self.add_page(page, content, window, cx);
            }
            Then::Back => self.remove_page(page, window, cx),
            Then::Refuse(reason) => self.refuse(reason, cx),
            Then::Record(recorder) => {
                recorder.focus(window, cx);
                if let Some(palette) = &mut self.palette {
                    palette.recorder = Some(recorder);
                }
                cx.notify();
            }
        }
    }

    fn refuse(&mut self, reason: SharedString, cx: &mut Context<Self>) {
        if let Some(palette) = &self.palette {
            let picker = palette.picker.clone();
            picker.update(cx, |picker, cx| picker.refuse(reason, cx));
        }
    }

    /// The page has its answer: only the ones under it are cancelled.
    fn answered(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(palette) = &mut self.palette {
            palette.pages.pop();
        }
        self.close_palette(window, cx);
    }

    /// A small list has faded out.
    pub fn drop_palette(&mut self) {
        self.palette.take_if(|palette| palette.closing);
    }
}
