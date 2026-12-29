//! What a pane shows under its header: the terminal of its block, or a screen of ours for the
//! blocks that need one.
//!
//! - [`PaneContent`] is made once in the life of a pane. It stays while the pane moves, is zoomed,
//!   or closes, and while another tab is on screen.
//! - **Its size is the size of its bounds, at the first layout and after.** A motion changes it
//!   once at most: at the start when the pane grows, at the end when it shrinks. A new pane has
//!   its last size from its first frame. The frame around cuts what is over.
//! - While the user drags a divider or an edge of the window, the size changes at each frame.
//! - [`PaneState`] says the rest.
//! - The press that gives the focus to a pane never arrives here, but the release after it does.

use crate::core::{Core, kinds};
use crate::files::{self, Place, open_app_link};
use crate::hosts;
use crate::server_view::message;
use crate::welcome::Welcome;
use crate::workspace::{Named, Workspace};
use dinorex_term_view::{Target, TerminalEvent, TerminalView};
use dinorex_ui::{Icon, Notice, NoticeKind, Settings};
use gpui::{
    App, ClipboardItem, Context, Entity, FocusHandle, Focusable, Hsla, Pixels, Point, Subscription,
    Window, div, prelude::*,
};
use rex_client::{BlockId, Needs, SessionId, Update};

#[derive(Clone, Debug, PartialEq)]
pub struct PaneState {
    pub session: SessionId,
    /// It can be a pending id, and then becomes the server's. Both work in `rex_client`.
    pub block: BlockId,
    /// Whether it is the focused pane of its tab. The window can still be inactive.
    pub focused: bool,
    /// The frame around the pane is on its way to another place.
    pub moving: bool,
    /// Its tab is the one on screen.
    pub visible: bool,
}

pub struct PaneContent {
    workspace: Entity<Workspace>,
    state: PaneState,
    shown: Shown,
}

enum Shown {
    Terminal {
        view: Entity<TerminalView>,
        _events: Subscription,
    },
    Welcome(Entity<Welcome>),
    /// Why there is nothing to see.
    Nothing(&'static str),
}

impl PaneContent {
    pub fn new(
        workspace: Entity<Workspace>,
        state: PaneState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let core = workspace.read(cx).core().clone();
        cx.subscribe(&core, Self::receive).detach();
        let mut this = Self {
            workspace,
            state,
            shown: Shown::Nothing(""),
        };
        this.open(window, cx);
        this
    }

    pub fn state(&self) -> &PaneState {
        &self.state
    }

    pub fn set_state(&mut self, state: PaneState, window: &mut Window, cx: &mut Context<Self>) {
        if self.state == state {
            return;
        }
        let before = std::mem::replace(&mut self.state, state);
        if before.session != self.state.session {
            self.open(window, cx);
        } else {
            self.tell_terminal(window, cx);
        }
        cx.notify();
    }

    /// Where the keys go when the pane has the focus.
    pub fn focus_handle(&self, cx: &App) -> Option<FocusHandle> {
        match &self.shown {
            Shown::Terminal { view, .. } => Some(view.focus_handle(cx)),
            Shown::Welcome(welcome) => Some(welcome.focus_handle(cx)),
            Shown::Nothing(_) => None,
        }
    }

    fn terminal(&self) -> Option<&Entity<TerminalView>> {
        match &self.shown {
            Shown::Terminal { view, .. } => Some(view),
            Shown::Welcome(_) | Shown::Nothing(_) => None,
        }
    }

    /// The background of the program, for the header of the pane.
    pub fn program_color(&self, cx: &App) -> Option<Hsla> {
        let terminal = self
            .terminal()
            .filter(|_| Settings::get(cx).program_color_in_header)?;
        terminal.read(cx).program_color(cx)
    }

    /// The mouse is doing something else now.
    pub fn let_go(&self, cx: &mut Context<Self>) {
        if let Some(terminal) = self.terminal() {
            terminal.update(cx, |terminal, _| terminal.let_go());
        }
    }

    /// This was dropped on the pane, there in the window.
    pub fn drop_item(&self, item: ClipboardItem, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(terminal) = self.terminal() else {
            return;
        };
        let item = self.workspace.read(cx).item_for(&self.place(), item, cx);
        terminal.update(cx, |terminal, cx| terminal.drop_item(item, Some(at), cx));
    }

    fn place(&self) -> Place {
        Place {
            session: self.state.session.clone(),
            block: self.state.block.clone(),
        }
    }

    fn is_welcome(&self, cx: &App) -> bool {
        let state = self.workspace.read(cx).core().read(cx).state();
        let session = state.session(&self.state.session);
        let block = session.and_then(|session| session.block(&self.state.block));
        block.is_some_and(|block| kinds::needs(block, &state.catalog) == Needs::Welcome)
    }

    /// Why this block has nothing to show in a pane.
    fn no_window(&self, cx: &App) -> Option<&'static str> {
        let state = self.workspace.read(cx).core().read(cx).state();
        let session = state.session(&self.state.session)?;
        let block = session.block(&self.state.block)?;
        match kinds::needs(block, &state.catalog) {
            Needs::Terminal | Needs::Welcome => None,
            Needs::Unknown => Some("dinorex cannot show this type of block yet."),
            Needs::Files => Some("This block copies files. It has nothing to show."),
            Needs::Tunnel => Some("This block forwards a port. It has nothing to show."),
            Needs::Microphone | Needs::Speaker => {
                Some("This block carries sound. It has nothing to show.")
            }
        }
    }

    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(why) = self.no_window(cx) {
            self.shown = Shown::Nothing(why);
            return;
        }
        if self.is_welcome(cx) {
            let (workspace, place) = (self.workspace.clone(), self.place());
            self.shown = Shown::Welcome(cx.new(|cx| Welcome::new(workspace, place, cx)));
            return;
        }
        let rex = self.workspace.read(cx).core().read(cx).rex().clone();
        let PaneState { session, block, .. } = &self.state;
        match TerminalView::open(&rex, session, block, window, cx) {
            Ok(terminal) => {
                let events = cx.subscribe_in(&terminal, window, Self::terminal_event);
                self.workspace
                    .update(cx, |workspace, cx| workspace.add_terminal(&terminal, cx));
                self.shown = Shown::Terminal {
                    view: terminal,
                    _events: events,
                };
                self.tell_terminal(window, cx);
            }
            Err(error) => crate::failure::tell(&error, cx),
        }
    }

    fn tell_terminal(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(terminal) = self.terminal() else {
            return;
        };
        let core = self.workspace.read(cx).core().read(cx);
        let host = (!core.is_same_computer()).then(|| hosts::name_of(core.host(), cx));
        terminal.update(cx, |terminal, cx| {
            terminal.set_host(host);
            terminal.set_block(&self.state.block, cx);
            terminal.set_inactive(!self.state.focused, cx);
            terminal.set_moving(self.state.moving, cx);
            terminal.set_visible(self.state.visible, window, cx);
        });
    }

    fn receive(&mut self, _: Entity<Core>, update: &Update, cx: &mut Context<Self>) {
        let Update::Block { block, event, .. } = update else {
            return;
        };
        if *block != self.state.block {
            return;
        }
        match &self.shown {
            Shown::Terminal { view, .. } => view.update(cx, |view, cx| view.block_event(event, cx)),
            Shown::Welcome(welcome) => {
                welcome.update(cx, |welcome, cx| welcome.block_event(event, cx))
            }
            Shown::Nothing(_) => {}
        }
    }

    fn terminal_event(
        &mut self,
        _: &Entity<TerminalView>,
        event: &TerminalEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TerminalEvent::Open(Target::Address(address)) => {
                let place = self.place();
                self.workspace.update(cx, |workspace, cx| {
                    workspace.open_address(&place, address, cx)
                });
            }
            TerminalEvent::Open(Target::App(address)) => open_app_link(address.clone(), cx),
            TerminalEvent::LinkRefused(scheme) => {
                let notice = Notice::new(NoticeKind::Warning, "Link Not Opened")
                    .detail(format!("The settings never open {scheme} links."));
                self.workspace
                    .update(cx, |workspace, cx| workspace.notify(notice, cx));
            }
            TerminalEvent::Open(Target::File { path, .. }) => cx.open_with_system(path),
            TerminalEvent::OpenElsewhere(path) => {
                let place = self.place();
                self.workspace
                    .update(cx, |workspace, cx| workspace.open_in_app(&place, path, cx));
            }
            TerminalEvent::Preview(links, first) => {
                let (place, links) = (self.place(), links.clone());
                self.workspace.update(cx, |workspace, cx| {
                    if workspace.is_typing_in(&place, window, cx) {
                        workspace.look(place, links, *first, window, cx)
                    }
                });
            }
            TerminalEvent::Sending(sending) => {
                let title = files::title("Sending", sending.count, sending.first.as_deref());
                let (block, control) = (self.state.block.clone(), sending.control.clone());
                files::follow(title, Some(block), control, cx);
            }
            TerminalEvent::DragOut(items) => {
                let (place, items) = (self.place(), items.clone());
                self.workspace.update(cx, |workspace, cx| {
                    workspace.drag_out(place, items, window, cx)
                });
            }
            TerminalEvent::Menu { position, link } => {
                let named = Named::Pane(self.state.session.clone(), self.state.block.clone());
                self.workspace.update(cx, |workspace, cx| {
                    workspace.open_terminal_menu(named, link.as_ref(), *position, window, cx)
                });
            }
            TerminalEvent::PasteTooLarge => {
                let notice = Notice::new(NoticeKind::Warning, "Nothing Pasted")
                    .detail("The text is too large for the Rex server.");
                self.workspace
                    .update(cx, |workspace, cx| workspace.notify(notice, cx));
            }
            TerminalEvent::ClipboardKept => {
                let notice = Notice::new(NoticeKind::Warning, "Clipboard Not Shared")
                    .detail("The program that asked for it is not there any more.");
                self.workspace
                    .update(cx, |workspace, cx| workspace.notify(notice, cx));
            }
            TerminalEvent::Written => self
                .workspace
                .update(cx, |workspace, cx| workspace.stop_sequence(cx)),
            TerminalEvent::CopyModeCharacter(character) => {
                self.workspace.update(cx, |workspace, cx| {
                    workspace.copy_mode_character(*character, window, cx)
                });
            }
            TerminalEvent::ProgramColor => cx.notify(),
            TerminalEvent::PasteFailed(error) => {
                crate::failure::tell_copy("Nothing Arrived", error, cx)
            }
            // Titles, bells and ends of programs are in the state of the core.
            _ => {}
        }
    }
}

impl Render for PaneContent {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let place = div().size_full();
        match &self.shown {
            Shown::Terminal { view, .. } => place.child(view.clone()),
            Shown::Welcome(welcome) => place.child(welcome.clone()),
            Shown::Nothing("") => place,
            Shown::Nothing(why) => {
                place.child(message(Icon::Package, "Nothing to Show", (*why).into(), cx))
            }
        }
    }
}
