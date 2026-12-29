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
use crate::copy::CopyAction;
use crate::frame::{Frame, Status};
use crate::link::Spot;
use crate::place::Toward;
use crate::reader::Reader;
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
/// How long a search can keep the output waiting.
const SEARCH_STEP: Duration = Duration::from_millis(1);
/// The history is packed this long after a change.
const PACK_AFTER: Duration = Duration::from_secs(2);
/// With more output than this in that time, it waits: a flood costs twice the CPU when it goes over
/// packed rows.
const FLOOD: usize = 256 * 1024;
/// It is done in small parts, with room for the output between them.
const PACK_STEP: Duration = Duration::from_millis(1);
const PACK_PAUSE: Duration = Duration::from_millis(2);
/// Copy mode waits this long for the end of a synchronized frame, not to show half of it.
const COPY_WAIT: Duration = Duration::from_millis(100);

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
    Drag {
        at: Position,
        block: bool,
    },
    Release(Position),
    ClearSelection,
    SelectAll,
    SelectedText(oneshot::Sender<Option<String>>),
    Spot(Position, oneshot::Sender<Option<Spot>>),
    Spots(oneshot::Sender<Vec<Spot>>),
    JumpToPrompt(Toward),
    /// Nothing ends the search.
    Search(Arc<str>),
    GoToMatch(Toward),
    EnterCopyMode,
    LeaveCopyMode,
    Copy(CopyAction),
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
    reader: Option<Reader>,
    /// Copy mode was asked for, and starts then at the latest.
    copy_due: Option<Instant>,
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
    next_pack: Option<Instant>,
    /// How much output came since the last look at what to pack.
    came: usize,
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
            reader: None,
            copy_due: None,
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
            next_pack: None,
            came: 0,
        }
    }

    /// Runs until the handle is dropped.
    pub async fn run(mut self) {
        loop {
            let deadline = self.next_deadline();
            let search = self.search_due();
            tokio::select! {
                biased;
                // What follows is for copy mode.
                command = self.commands.recv(), if self.copy_due.is_none() => match command {
                    Some(command) => self.obey(command),
                    None => return,
                },
                _ = self.shared.seen.notified() => {}
                _ = sleep_until(deadline.unwrap_or(self.start)), if deadline.is_some() => {}
                output = self.source.recv(), if self.ended.is_none() => {
                    self.apply(output.unwrap_or(TerminalOutput::Ended(None)));
                    self.apply_waiting();
                }
                _ = sleep_until(search.unwrap_or(self.start)), if search.is_some() => {}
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
        self.pack_later(Instant::now());
        let done = match output {
            TerminalOutput::Snapshot(snapshot) => self.restore(&snapshot),
            TerminalOutput::Bytes(bytes) => {
                self.write(&bytes);
                Ok(())
            }
            TerminalOutput::Resize(size) => self.read(|reader| reader.resize(&size)),
            TerminalOutput::Theme(theme) => self.read(|reader| reader.set_theme(&theme)),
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
        self.came += bytes.len();
        if let Some(query) = self.finder.find(bytes) {
            self.queries.send_replace(Some(query));
        }
        let is_due = self.is_looked_at() && self.last_picture.elapsed() >= FRAME;
        let Some(reader) = &mut self.reader else {
            return;
        };
        let look = is_due && !reader.is_copying();
        if reader.live.write_and_look(bytes, look) {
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
                match &mut self.reader {
                    Some(reader) => reader.replace(screen),
                    None => {
                        self.reader = Some(Reader::new(screen));
                        Ok(())
                    }
                }
            }
            Err(error) => {
                // Nothing that follows makes sense without it.
                self.ended = Some(Some(format!("the screen cannot be read: {error}")));
                Err(error)
            }
        }
    }

    fn read(&mut self, act: impl FnOnce(&mut Reader) -> Result<()>) -> Result<()> {
        match &mut self.reader {
            Some(reader) => act(reader),
            None => Ok(()),
        }
    }

    fn obey(&mut self, command: Command) {
        let now = self.start.elapsed();
        let is_question = matches!(
            command,
            Command::SelectedText(_) | Command::Spot(..) | Command::Spots(_)
        );
        self.changed |= !is_question;
        let done = match command {
            Command::Typed => self.read(|reader| reader.live.typed()),
            Command::Scroll(to) => self.read(|reader| reader.scroll(to)),
            Command::Press(at, press) => self.read(|reader| reader.press(at, press, now)),
            Command::Drag { at, block } => {
                self.read(|reader| reader.change_selection(|screen| screen.drag(at, block)))
            }
            Command::Release(at) => {
                self.read(|reader| reader.change_selection(|screen| screen.release(at)))
            }
            Command::ClearSelection => {
                self.read(|reader| reader.change_selection(Screen::clear_selection))
            }
            Command::SelectAll => self.read(|reader| reader.change_selection(Screen::select_all)),
            Command::SelectedText(answer) => {
                let text = self
                    .reader
                    .as_ref()
                    .map(|reader| reader.shown().selected_text());
                let _ = answer.send(text.and_then(|text| text.ok().flatten()));
                Ok(())
            }
            Command::Spot(at, answer) => {
                let spot = self.reader.as_ref().map(|reader| reader.shown().spot(at));
                let _ = answer.send(spot.and_then(|spot| spot.ok().flatten()));
                Ok(())
            }
            Command::Spots(answer) => {
                let spots = self.reader.as_ref().map(|reader| reader.shown().spots());
                let _ = answer.send(spots.and_then(|spots| spots.ok()).unwrap_or_default());
                Ok(())
            }
            Command::JumpToPrompt(toward) => self.read(|reader| reader.jump_to_prompt(toward)),
            Command::Search(text) => self.read(|reader| reader.search(text)),
            Command::GoToMatch(toward) => self.read(|reader| {
                reader.go_to_match(toward);
                Ok(())
            }),
            Command::EnterCopyMode => {
                self.copy_due = Some(Instant::now() + COPY_WAIT);
                Ok(())
            }
            Command::LeaveCopyMode => self.read(Reader::leave_copy_mode),
            Command::Copy(action) => self.read(|reader| reader.copy(action)),
            Command::Visible(visible) => {
                self.visible = visible;
                Ok(())
            }
            Command::CursorDefaults(defaults) => {
                self.cursor_defaults = defaults;
                self.read(|reader| reader.live.set_cursor_defaults(defaults))
            }
        };
        if let Err(error) = done {
            log::warn!("a command failed: {error}");
        }
        self.tell_situation();
    }

    /// A full history takes about 65 MB, and a few when it is packed. Ghostty opens again what is
    /// shown or searched.
    fn pack(&mut self, now: Instant) -> Result<()> {
        if self.next_pack.is_none_or(|due| due > now) {
            return Ok(());
        }
        self.next_pack = None;
        if std::mem::take(&mut self.came) > FLOOD {
            self.pack_later(now);
            return Ok(());
        }
        let Some(reader) = &mut self.reader else {
            return Ok(());
        };
        while reader.pack()? {
            if now.elapsed() > PACK_STEP {
                self.next_pack = Some(Instant::now() + PACK_PAUSE);
                break;
            }
        }
        Ok(())
    }

    /// Output, a frame or a search can open or add a part of the history.
    fn pack_later(&mut self, now: Instant) {
        self.next_pack.get_or_insert(now + PACK_AFTER);
    }

    /// Does what is due now.
    fn work(&mut self) -> Result<()> {
        let now = Instant::now();
        self.pack(now)?;
        self.scroll_selection(now)?;
        if self.next_animation.is_some_and(|due| due <= now) {
            self.next_animation = None;
            self.changed = true;
        }
        if self.end_of_hold().is_some_and(|due| due <= now) {
            self.read(|reader| reader.live.stop_hold())?;
            self.changed = true;
        }
        self.enter_copy_mode(now)?;
        self.search(now)?;
        if self.frame_due().is_some_and(|due| due <= now) {
            self.draw(now)?;
        }
        Ok(())
    }

    fn enter_copy_mode(&mut self, now: Instant) -> Result<()> {
        let is_held = self.is_held();
        if self.copy_due.is_none_or(|due| is_held && due > now) {
            return Ok(());
        }
        self.copy_due = None;
        self.changed = true;
        self.read(Reader::enter_copy_mode)?;
        self.tell_situation();
        Ok(())
    }

    fn search(&mut self, now: Instant) -> Result<()> {
        if self.search_due().is_none_or(|due| due > now) {
            return Ok(());
        }
        let Some(reader) = &mut self.reader else {
            return Ok(());
        };
        match reader.search_more(SEARCH_STEP) {
            Ok(is_new) => {
                self.changed |= is_new;
                self.pack_later(now);
            }
            Err(error) => {
                // It would fail again and again.
                reader.search(Arc::default())?;
                return Err(error);
            }
        }
        Ok(())
    }

    fn search_due(&self) -> Option<Instant> {
        let reader = self.reader.as_ref().filter(|_| self.is_looked_at());
        reader?.search_due().map(Instant::from_std)
    }

    fn scroll_selection(&mut self, now: Instant) -> Result<()> {
        let Some(reader) = &mut self.reader else {
            return Ok(());
        };
        if !reader.shown().wants_selection_scroll() {
            self.next_selection_scroll = None;
            return Ok(());
        }
        let due = *self
            .next_selection_scroll
            .get_or_insert(now + SELECTION_SCROLL);
        if due <= now {
            reader.change_selection(Screen::scroll_selection)?;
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
        self.is_held().then(|| self.held_since + MAX_HOLD)
    }

    fn is_held(&self) -> bool {
        let reader = self.reader.as_ref();
        reader.is_some_and(|reader| reader.live.is_held())
    }

    fn next_deadline(&self) -> Option<Instant> {
        let animation = self.next_animation.filter(|_| self.is_looked_at());
        [
            self.frame_due(),
            animation,
            self.end_of_hold(),
            self.next_selection_scroll,
            self.copy_due,
            self.next_pack,
        ]
        .into_iter()
        .flatten()
        .min()
    }

    fn draw(&mut self, now: Instant) -> Result<()> {
        self.changed = false;
        self.last_frame = now;
        self.pack_later(now);
        let mut frame = Frame::default();
        if let Some(reader) = &mut self.reader {
            let next = reader.animate(now - self.start)?;
            self.next_animation = next.map(|time| self.start + time);
            frame = reader.frame()?;
        }
        frame.status = self.status();
        let is_over = matches!(frame.status, Status::Exited(_) | Status::Ended(_));
        if is_over && frame.copying.is_none() {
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
        } else if self.reader.is_some() {
            Status::Live
        } else {
            Status::Opening
        }
    }

    fn tell_situation(&self) {
        if let Some(Ok(now)) = self.reader.as_ref().map(Reader::situation) {
            *self.shared.lock_situation() = now;
        }
    }
}
