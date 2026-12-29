//! What a pane shows under its header: the terminal of its block.
//!
//! - [`PaneContent`] is made once in the life of a pane. It stays while the pane moves, is zoomed,
//!   or closes, and while another tab is on screen.
//! - **Its size is the size of its bounds, at the first layout and after.** A motion changes it
//!   once at most: at the start when the pane grows, at the end when it shrinks. A new pane has
//!   its last size from its first frame. The frame around cuts what is over.
//! - While the user drags a divider or an edge of the window, the size changes at each frame.
//! - [`PaneState`] says the rest.
//! - The press that gives the focus to a pane never arrives here, but the release after it does.

use crate::core::Core;
use crate::workspace::{Named, Workspace};
use dinorex_term_view::{Target, TerminalEvent, TerminalView};
use dinorex_ui::{Notice, NoticeKind};
use gpui::{
    App, ClipboardItem, Context, Entity, FocusHandle, Focusable, Subscription, Window, div,
    prelude::*,
};
use rex_client::{BlockId, SessionId, Update};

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
    /// `None` only when the connection is closed for good.
    terminal: Option<Entity<TerminalView>>,
    _terminal_events: Option<Subscription>,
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
            terminal: None,
            _terminal_events: None,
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
        Some(self.terminal.as_ref()?.focus_handle(cx))
    }

    /// The mouse is doing something else now.
    pub fn let_go(&self, cx: &mut Context<Self>) {
        if let Some(terminal) = &self.terminal {
            terminal.update(cx, |terminal, _| terminal.let_go());
        }
    }

    /// Another program has dropped this on the pane.
    pub fn drop_item(&self, item: ClipboardItem, cx: &mut Context<Self>) {
        if let Some(terminal) = &self.terminal {
            terminal.update(cx, |terminal, cx| terminal.drop_item(item, cx));
        }
    }

    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rex = self.workspace.read(cx).core().read(cx).rex().clone();
        let PaneState { session, block, .. } = &self.state;
        match TerminalView::open(&rex, session, block, window, cx) {
            Ok(terminal) => {
                let events = cx.subscribe_in(&terminal, window, Self::terminal_event);
                self._terminal_events = Some(events);
                self.workspace
                    .update(cx, |workspace, cx| workspace.add_terminal(&terminal, cx));
                self.terminal = Some(terminal);
                self.tell_terminal(window, cx);
            }
            Err(error) => crate::failure::tell(&error, cx),
        }
    }

    fn tell_terminal(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(terminal) = &self.terminal else {
            return;
        };
        terminal.update(cx, |terminal, cx| {
            terminal.set_block(&self.state.block, cx);
            terminal.set_inactive(!self.state.focused, cx);
            terminal.set_moving(self.state.moving, cx);
            terminal.set_visible(self.state.visible, window, cx);
        });
    }

    fn receive(&mut self, _: Entity<Core>, update: &Update, cx: &mut Context<Self>) {
        if let (Update::Block { block, event, .. }, Some(terminal)) = (update, &self.terminal)
            && *block == self.state.block
        {
            terminal.update(cx, |terminal, cx| terminal.block_event(event, cx));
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
            TerminalEvent::Open(Target::Address(address)) => cx.open_url(address),
            TerminalEvent::Open(Target::File { path, .. }) => cx.open_with_system(path),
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
            TerminalEvent::PasteFailed(error) => crate::failure::tell(error, cx),
            // Titles, bells and ends of programs are in the state of the core.
            _ => {}
        }
    }
}

impl Render for PaneContent {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().children(self.terminal.clone())
    }
}
