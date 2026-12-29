//! The thread of a terminal. It sleeps until something comes: output, a wish of the user, or the
//! time of the next frame.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use rex_client::{TerminalOutput, TerminalStream};
use tokio::sync::{Notify, mpsc, oneshot, watch};
use tokio::time::{Instant, sleep_until};

use crate::Result;
use crate::clipboard::{ClipboardQuery, Finder};
use crate::frame::{Frame, Status};
use crate::link::Spot;
use crate::router::Situation;
use crate::screen::{CursorDefaults, Screen, ScrollTo};
use crate::selection::{Position, Press};

/// Frames are at least this far apart. It is less than a display needs, so that the frame it
/// draws is never old.
const FRAME: Duration = Duration::from_millis(4);
/// After this many frames that nobody looked at, the next one waits for a look. A window that is
/// covered does not draw, and does not say so.
const MAX_UNSEEN: u32 = 8;
/// A program that starts a synchronized frame and does not finish it is shown anyway.
const MAX_HOLD: Duration = Duration::from_secs(1);
/// One row each time while a selection is dragged outside the grid.
const SELECTION_SCROLL: Duration = Duration::from_millis(15);

/// Where the output comes from.
pub trait Source: Send + 'static {
    /// The next part. `None` when nothing will come any more. A call can be dropped and made
    /// again without losing a part.
    fn recv(&mut self) -> impl Future<Output = Option<TerminalOutput>>;
    /// The next part if it is already there.
    fn try_recv(&mut self) -> Option<TerminalOutput>;
}

impl Source for TerminalStream {
    async fn recv(&mut self) -> Option<TerminalOutput> {
        TerminalStream::recv(self).await
    }

    fn try_recv(&mut self) -> Option<TerminalOutput> {
        TerminalStream::try_recv(self)
    }
}

/// For tests and measures.
impl Source for mpsc::Receiver<TerminalOutput> {
    async fn recv(&mut self) -> Option<TerminalOutput> {
        mpsc::Receiver::recv(self).await
    }

    fn try_recv(&mut self) -> Option<TerminalOutput> {
        mpsc::Receiver::try_recv(self).ok()
    }
}

pub(crate) enum Command {
    Typed,
    Scroll(ScrollTo),
    Press(Position, Press),
    Drag { at: Position, block: bool },
    Release(Position),
    ClearSelection,
    SelectAll,
    SelectedText(oneshot::Sender<Option<String>>),
    Spot(Position, oneshot::Sender<Option<Spot>>),
    Visible(bool),
    CursorDefaults(CursorDefaults),
}

/// What the thread and the handle both see.
pub(crate) struct Shared {
    situation: Mutex<Situation>,
    unseen: AtomicU32,
    seen: Notify,
}

impl Shared {
    pub fn new() -> Self {
        Shared {
            situation: Mutex::default(),
            unseen: AtomicU32::new(0),
            seen: Notify::new(),
        }
    }

    pub fn situation(&self) -> Situation {
        *self.lock_situation()
    }

    fn lock_situation(&self) -> MutexGuard<'_, Situation> {
        let situation = self.situation.lock();
        situation.unwrap_or_else(PoisonError::into_inner)
    }

    /// Somebody looked at the last frame.
    pub fn mark_seen(&self) {
        if self.unseen.swap(0, Ordering::Relaxed) >= MAX_UNSEEN {
            self.seen.notify_one();
        }
    }
}

pub(crate) struct Engine<S> {
    source: S,
    commands: mpsc::UnboundedReceiver<Command>,
    frames: watch::Sender<Arc<Frame>>,
    queries: watch::Sender<Option<ClipboardQuery>>,
    finder: Finder,
    shared: Arc<Shared>,
    /// `None` until the first snapshot.
    screen: Option<Screen>,
    cursor_defaults: CursorDefaults,
    /// The clock of clicks and animations.
    start: Instant,

    reconnecting: bool,
    exited: Option<i64>,
    ended: Option<Option<String>>,

    visible: bool,
    /// Something changed since the last frame.
    changed: bool,
    last_frame: Instant,
    /// When the screen was last read at the start of a synchronized frame.
    last_picture: Instant,
    held_since: Instant,
    next_animation: Option<Instant>,
    next_selection_scroll: Option<Instant>,
}

impl<S: Source> Engine<S> {
    pub fn new(
        source: S,
        commands: mpsc::UnboundedReceiver<Command>,
        frames: watch::Sender<Arc<Frame>>,
        queries: watch::Sender<Option<ClipboardQuery>>,
        shared: Arc<Shared>,
        cursor_defaults: CursorDefaults,
    ) -> Self {
        let now = Instant::now();
        Engine {
            source,
            commands,
            frames,
            queries,
            finder: Finder::default(),
            shared,
            screen: None,
            cursor_defaults,
            start: now,
            reconnecting: false,
            exited: None,
            ended: None,
            visible: true,
            changed: false,
            last_frame: now,
            last_picture: now,
            held_since: now,
            next_animation: None,
            next_selection_scroll: None,
        }
    }

    /// Runs until the handle is dropped.
    pub async fn run(mut self) {
        loop {
            let deadline = self.next_deadline();
            tokio::select! {
                biased;
                command = self.commands.recv() => match command {
                    Some(command) => self.obey(command),
                    None => return,
                },
                _ = self.shared.seen.notified() => {}
                _ = sleep_until(deadline.unwrap_or(self.start)), if deadline.is_some() => {}
                output = self.source.recv(), if self.ended.is_none() => {
                    self.apply(output.unwrap_or(TerminalOutput::Ended(None)));
                    self.apply_waiting();
                }
            }
            if let Err(error) = self.work() {
                log::warn!("the terminal was not drawn: {error}");
            }
        }
    }

    /// Takes what is already there before a frame, but not for longer than a frame.
    fn apply_waiting(&mut self) {
        let start = Instant::now();
        while start.elapsed() < FRAME
            && let Some(output) = self.source.try_recv()
        {
            self.apply(output);
        }
    }

    fn apply(&mut self, output: TerminalOutput) {
        self.changed = true;
        let done = match output {
            TerminalOutput::Snapshot(snapshot) => self.restore(&snapshot),
            TerminalOutput::Bytes(bytes) => {
                self.write(&bytes);
                Ok(())
            }
            TerminalOutput::Resize(size) => self.with_screen(|screen| screen.resize(&size)),
            TerminalOutput::Theme(theme) => self.with_screen(|screen| screen.set_theme(&theme)),
            TerminalOutput::Exited { code } => {
                self.exited = Some(code);
                Ok(())
            }
            TerminalOutput::Reconnecting => {
                self.reconnecting = true;
                Ok(())
            }
            TerminalOutput::Resumed => {
                self.reconnecting = false;
                Ok(())
            }
            TerminalOutput::Ended(error) => {
                self.ended = Some(error.map(|error| error.to_string()));
                Ok(())
            }
        };
        if let Err(error) = done {
            log::warn!("a part of the output was not applied: {error}");
        }
        self.tell_situation();
    }

    fn write(&mut self, bytes: &[u8]) {
        if let Some(query) = self.finder.find(bytes) {
            self.queries.send_replace(Some(query));
        }
        let look = self.is_looked_at() && self.last_picture.elapsed() >= FRAME;
        if let Some(screen) = &mut self.screen
            && screen.write_and_look(bytes, look)
        {
            self.held_since = Instant::now();
            if look {
                self.last_picture = self.held_since;
            }
        }
    }

    /// Starts over from what the server sent.
    fn restore(&mut self, snapshot: &[u8]) -> Result<()> {
        self.reconnecting = false;
        self.exited = None;
        self.finder = Finder::default();
        self.held_since = Instant::now();
        match Screen::from_snapshot(snapshot) {
            Ok(mut screen) => {
                screen.set_cursor_defaults(self.cursor_defaults)?;
                self.screen = Some(screen);
                Ok(())
            }
            Err(error) => {
                // Nothing that follows makes sense without it.
                self.ended = Some(Some(format!("the screen cannot be read: {error}")));
                Err(error)
            }
        }
    }

    fn with_screen(&mut self, act: impl FnOnce(&mut Screen) -> Result<()>) -> Result<()> {
        match &mut self.screen {
            Some(screen) => act(screen),
            None => Ok(()),
        }
    }

    fn obey(&mut self, command: Command) {
        let now = self.start.elapsed();
        let is_question = matches!(command, Command::SelectedText(_) | Command::Spot(..));
        self.changed |= !is_question;
        let done = match command {
            Command::Typed => self.with_screen(Screen::typed),
            Command::Scroll(to) => self.with_screen(|screen| screen.scroll(to)),
            Command::Press(at, press) => self.with_screen(|screen| screen.press(at, press, now)),
            Command::Drag { at, block } => self.with_screen(|screen| screen.drag(at, block)),
            Command::Release(at) => self.with_screen(|screen| screen.release(at)),
            Command::ClearSelection => self.with_screen(Screen::clear_selection),
            Command::SelectAll => self.with_screen(Screen::select_all),
            Command::SelectedText(answer) => {
                let text = self.screen.as_ref().map(Screen::selected_text);
                let _ = answer.send(text.and_then(|text| text.ok().flatten()));
                Ok(())
            }
            Command::Spot(at, answer) => {
                let spot = self.screen.as_ref().map(|screen| screen.spot(at));
                let _ = answer.send(spot.and_then(|spot| spot.ok().flatten()));
                Ok(())
            }
            Command::Visible(visible) => {
                self.visible = visible;
                Ok(())
            }
            Command::CursorDefaults(defaults) => {
                self.cursor_defaults = defaults;
                self.with_screen(|screen| screen.set_cursor_defaults(defaults))
            }
        };
        if let Err(error) = done {
            log::warn!("a command failed: {error}");
        }
    }

    /// Does what is due now.
    fn work(&mut self) -> Result<()> {
        let now = Instant::now();
        self.scroll_selection(now)?;
        if self.next_animation.is_some_and(|due| due <= now) {
            self.next_animation = None;
            self.changed = true;
        }
        if self.end_of_hold().is_some_and(|due| due <= now) {
            self.with_screen(Screen::stop_hold)?;
            self.changed = true;
        }
        if self.frame_due().is_some_and(|due| due <= now) {
            self.draw(now)?;
        }
        Ok(())
    }

    fn scroll_selection(&mut self, now: Instant) -> Result<()> {
        let Some(screen) = &mut self.screen else {
            return Ok(());
        };
        if !screen.wants_selection_scroll() {
            self.next_selection_scroll = None;
            return Ok(());
        }
        let due = *self
            .next_selection_scroll
            .get_or_insert(now + SELECTION_SCROLL);
        if due <= now {
            screen.scroll_selection()?;
            self.changed = true;
            self.next_selection_scroll = Some(now + SELECTION_SCROLL);
        }
        Ok(())
    }

    /// When the next frame can be drawn. `None` if there is no need for one.
    fn frame_due(&self) -> Option<Instant> {
        let due = self.changed && self.is_looked_at();
        due.then(|| self.last_frame + FRAME)
    }

    /// False in a hidden tab or a covered window.
    fn is_looked_at(&self) -> bool {
        self.visible && self.shared.unseen.load(Ordering::Relaxed) < MAX_UNSEEN
    }

    fn end_of_hold(&self) -> Option<Instant> {
        let held = self.screen.as_ref().is_some_and(Screen::is_held);
        held.then(|| self.held_since + MAX_HOLD)
    }

    fn next_deadline(&self) -> Option<Instant> {
        let animation = self.next_animation.filter(|_| self.is_looked_at());
        [
            self.frame_due(),
            animation,
            self.end_of_hold(),
            self.next_selection_scroll,
        ]
        .into_iter()
        .flatten()
        .min()
    }

    fn draw(&mut self, now: Instant) -> Result<()> {
        self.changed = false;
        self.last_frame = now;
        let mut frame = Frame::default();
        if let Some(screen) = &mut self.screen {
            let next = screen.animate(now - self.start)?;
            self.next_animation = next.map(|time| self.start + time);
            frame = screen.frame()?;
        }
        frame.status = self.status();
        if matches!(frame.status, Status::Exited(_) | Status::Ended(_)) {
            frame.cursor = None;
        }
        if frame != **self.frames.borrow() {
            self.shared.unseen.fetch_add(1, Ordering::Relaxed);
            self.frames.send_replace(Arc::new(frame));
        }
        Ok(())
    }

    fn status(&self) -> Status {
        if let Some(reason) = &self.ended {
            Status::Ended(reason.clone())
        } else if self.reconnecting {
            Status::Reconnecting
        } else if let Some(code) = self.exited {
            Status::Exited(code)
        } else if self.screen.is_some() {
            Status::Live
        } else {
            Status::Opening
        }
    }

    fn tell_situation(&self) {
        if let Some(Ok(now)) = self.screen.as_ref().map(Screen::situation) {
            *self.shared.lock_situation() = now;
        }
    }
}
