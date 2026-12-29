//! The handle of a terminal, for the thread that draws. Nothing here waits.

use std::sync::Arc;

use rex_client::{BlockId, Input, KeyAction, Mods, MouseButton, Rex, SessionId};
use tokio::sync::{mpsc, oneshot, watch};

use crate::clipboard::{ClipboardQueries, ClipboardQuery};
use crate::copy::{CopyAction, Motion, Selecting};
use crate::engine::{Command, Engine, Shared, Source};
use crate::frame::{Frame, Status};
use crate::link::Spot;
use crate::place::Toward;
use crate::router::{Action, Router};
use crate::screen::{CursorDefaults, ScrollTo};
use crate::selection::Position;

pub struct Terminal {
    commands: mpsc::UnboundedSender<Command>,
    frames: watch::Receiver<Arc<Frame>>,
    queries: watch::Receiver<Option<ClipboardQuery>>,
    shared: Arc<Shared>,
    router: Router,
    send: Box<dyn Fn(&Input) + Send>,
}

impl Terminal {
    /// Opens the terminal of a block. Dropping it closes the stream.
    pub fn open(
        rex: &Rex,
        session: &SessionId,
        block: &BlockId,
        cursor: CursorDefaults,
    ) -> rex_client::Result<Self> {
        let source = rex.open_terminal(session, block)?;
        let (rex, session, block) = (rex.clone(), session.clone(), block.clone());
        let send = move |input: &Input| {
            // Without a connection what the user types is lost, and the frame says so.
            if let Err(error) = rex.input(&session, &block, input) {
                log::debug!("an input was not sent: {error}");
            }
        };
        Ok(Self::start(source, send, cursor))
    }

    /// The same with any source of output, and any place to send the input.
    pub fn start(
        source: impl Source,
        send: impl Fn(&Input) + Send + 'static,
        cursor: CursorDefaults,
    ) -> Self {
        let (commands, receiver) = mpsc::unbounded_channel();
        let (sender, frames) = watch::channel(Arc::default());
        let (query_sender, queries) = watch::channel(None);
        let shared = Arc::new(Shared::new());
        let for_thread = shared.clone();
        let run = move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("a runtime without I/O");
            let engine = Engine::new(source, receiver, sender, query_sender, for_thread, cursor);
            runtime.block_on(engine.run());
        };
        std::thread::Builder::new()
            .name("terminal".into())
            .spawn(run)
            .expect("a new thread");
        Terminal {
            commands,
            frames,
            queries,
            shared,
            router: Router::default(),
            send: Box::new(send),
        }
    }

    /// The last frame. Call it each time you draw, and only then: it is how the terminal knows
    /// that somebody looks. Without looks it stops making frames.
    pub fn frame(&self) -> Arc<Frame> {
        self.shared.mark_seen();
        self.frames.borrow().clone()
    }

    /// The status of the last frame. It does not count as a look.
    pub fn status(&self) -> Status {
        self.frames.borrow().status.clone()
    }

    /// The last frame, to learn something from it. It does not count as a look.
    pub fn peek(&self) -> Arc<Frame> {
        self.frames.borrow().clone()
    }

    /// Tells when there is a new frame. Each view of the terminal needs its own.
    pub fn frames(&self) -> Frames {
        Frames(self.frames.clone())
    }

    /// The programs that ask to read the clipboard. Ask the user before you answer.
    pub fn clipboard_queries(&self) -> ClipboardQueries {
        ClipboardQueries(self.queries.clone())
    }

    /// Call it with `false` when the terminal is not on screen, such as in another tab.
    pub fn set_visible(&self, visible: bool) {
        self.command(Command::Visible(visible));
    }

    pub fn set_cursor_defaults(&self, defaults: CursorDefaults) {
        self.command(Command::CursorDefaults(defaults));
    }

    /// Sends a key, a text or a paste. What types also clears the selection and goes back to the
    /// bottom. For the mouse, use the functions below.
    pub fn input(&self, input: &Input) {
        (self.send)(input);
        if types(input) {
            self.command(Command::Typed);
        }
    }

    /// Returns false when the terminal does not use this press. Then the right button can open a
    /// menu, and the middle one can paste.
    ///
    /// Do not send the click that gives the focus to the pane: its release is dropped too.
    pub fn mouse_down(&mut self, button: MouseButton, at: Position, mods: Mods) -> bool {
        let now = self.shared.situation();
        let actions = self.router.press(&now, button, at, mods);
        let used = !actions.is_empty();
        self.act(actions);
        used
    }

    /// True from a press that the terminal used to its release.
    pub fn holds_button(&self) -> bool {
        self.router.holds_button()
    }

    /// Call it when the releases of the buttons will not come, such as when the terminal hides.
    pub fn let_go(&mut self) {
        let now = self.shared.situation();
        let actions = self.router.let_go(&now);
        self.act(actions);
    }

    /// Also call it when the pointer is outside the grid, while [`Terminal::holds_button`].
    pub fn mouse_move(&mut self, at: Position, mods: Mods) {
        let now = self.shared.situation();
        let actions = self.router.motion(&now, at, mods);
        self.act(actions);
    }

    /// Returns true when it ends a press of the selection: there can be a text to copy.
    pub fn mouse_up(&mut self, button: MouseButton, at: Position, mods: Mods) -> bool {
        let now = self.shared.situation();
        let actions = self.router.release(&now, button, at, mods);
        let selects = matches!(actions[..], [Action::Release(_)]);
        self.act(actions);
        selects
    }

    /// `columns` and `rows` say how far to scroll, up and left if negative. Parts of a row move
    /// the view by pixels. Give whole rows for a view that jumps.
    pub fn wheel(&mut self, columns: f64, rows: f64, at: Position, mods: Mods) {
        let now = self.shared.situation();
        let actions = self.router.wheel(&now, columns, rows, at, mods);
        self.act(actions);
    }

    pub fn scroll(&self, to: ScrollTo) {
        self.command(Command::Scroll(to));
    }

    pub fn select_all(&self) {
        self.command(Command::SelectAll);
    }

    pub fn clear_selection(&self) {
        self.command(Command::ClearSelection);
    }

    /// The text to copy. `None` without a selection.
    pub fn selected_text(&self) -> impl Future<Output = Option<String>> + Send + use<> {
        let (sender, receiver) = oneshot::channel();
        self.command(Command::SelectedText(sender));
        async { receiver.await.ok().flatten() }
    }

    /// The text around a position. [`Spot::link`] finds the link in it.
    pub fn spot(&self, at: Position) -> impl Future<Output = Option<Spot>> + Send + use<> {
        let (sender, receiver) = oneshot::channel();
        self.command(Command::Spot(at, sender));
        async { receiver.await.ok().flatten() }
    }

    /// The text of all the lines on screen, from top to bottom. [`Spot::links`] finds their links.
    pub fn spots(&self) -> impl Future<Output = Vec<Spot>> + Send + use<> {
        let (sender, receiver) = oneshot::channel();
        self.command(Command::Spots(sender));
        async { receiver.await.unwrap_or_default() }
    }

    /// Scrolls to the next prompt, if the shell marks them. In copy mode the cursor goes there.
    pub fn jump_to_prompt(&self, toward: Toward) {
        self.command(Command::JumpToPrompt(toward));
    }

    /// Marks this text in all of the terminal, and goes to the newest match. In copy mode it only
    /// marks. An empty text ends the search. See [`Frame::found`] and [`Line::matches`].
    ///
    /// [`Line::matches`]: crate::Line::matches
    pub fn search(&self, text: impl Into<Arc<str>>) {
        self.command(Command::Search(text.into()));
    }

    /// Goes to the next match, and around the end. In copy mode it starts from the cursor.
    pub fn go_to_match(&self, toward: Toward) {
        self.command(Command::GoToMatch(toward));
    }

    /// The frames then have [`Frame::copying`], and stand still while the program goes on.
    pub fn enter_copy_mode(&self) {
        self.command(Command::EnterCopyMode);
    }

    /// Ask for [`Terminal::selected_text`] before.
    pub fn leave_copy_mode(&self) {
        self.command(Command::LeaveCopyMode);
    }

    /// Moves the cursor of copy mode. With `select` it selects from where the cursor was.
    pub fn copy_go(&self, motion: Motion, count: Option<u32>, select: bool) {
        self.command(Command::Copy(CopyAction::Go {
            motion,
            count,
            select,
        }));
    }

    /// Starts to select in copy mode, or stops if it already selects that way.
    pub fn copy_select(&self, selecting: Selecting) {
        self.command(Command::Copy(CopyAction::Select(selecting)));
    }

    /// Goes to the other end of the selection of copy mode.
    pub fn copy_swap_ends(&self) {
        self.command(Command::Copy(CopyAction::SwapEnds));
    }

    /// Selects from the cursor of copy mode to the end of its line.
    pub fn copy_select_line_end(&self) {
        self.command(Command::Copy(CopyAction::SelectLineEnd));
    }

    fn act(&self, actions: Vec<Action>) {
        for action in actions {
            let command = match action {
                Action::Program(input) => {
                    (self.send)(&input);
                    continue;
                }
                Action::Press(at, press) => Command::Press(at, press),
                Action::Drag { at, block } => Command::Drag { at, block },
                Action::Release(at) => Command::Release(at),
                Action::ClearSelection => Command::ClearSelection,
                Action::Scroll(rows) => Command::Scroll(ScrollTo::Lines(rows)),
            };
            self.command(command);
        }
    }

    fn command(&self, command: Command) {
        // The thread only ends with this handle.
        let _ = self.commands.send(command);
    }
}

/// See [`Terminal::frames`].
pub struct Frames(watch::Receiver<Arc<Frame>>);

impl Frames {
    /// Waits for a frame that this view has not been told about. Works on any executor.
    /// Returns false when the terminal is gone.
    pub async fn changed(&mut self) -> bool {
        self.0.changed().await.is_ok()
    }
}

/// Whether the user typed something, and did not only hold a modifier or let a key go.
fn types(input: &Input) -> bool {
    const MODIFIERS: [&str; 6] = ["shift", "control", "alt", "meta", "caps_lock", "num_lock"];
    match input {
        Input::Key(key) => {
            let is_modifier = MODIFIERS.iter().any(|name| key.key.starts_with(name));
            key.action != KeyAction::Release && !key.composing && !is_modifier
        }
        Input::Text(_) | Input::Paste(_) => true,
        Input::Mouse(_) | Input::Wheel(_) | Input::Focus(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rex_client::Key;

    #[test]
    fn a_modifier_or_a_release_does_not_type() {
        let key = |name: &'static str| Input::Key(Key::press(name));
        assert!(types(&key("key_a")));
        assert!(types(&key("arrow_up")));
        assert!(types(&Input::Paste("a".into())));
        assert!(!types(&key("shift_left")));
        assert!(!types(&key("control_right")));
        assert!(!types(&Input::Focus(true)));
        let release = Key {
            action: KeyAction::Release,
            ..Key::press("key_a")
        };
        assert!(!types(&Input::Key(release)));
    }
}
