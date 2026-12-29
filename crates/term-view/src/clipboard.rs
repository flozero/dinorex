//! Copy and paste.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use dinorex_term::ScrollTo;
use dinorex_ui::Settings;
use futures::channel::oneshot;
use futures::future::select;
use gpui::{AppContext, ClipboardItem, Context, Keystroke, Pixels, Point, Task, Window};
use rex_client::{Cell, Dropped, Input, Key, KeyAction, TransferControl};

use crate::actions::*;
use crate::keys;
use crate::paste;
use crate::prompt::Prompt;
use crate::view::{TerminalEvent, TerminalView};

impl TerminalView {
    pub(crate) fn copy(&mut self, _: &Copy, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_copying() && self.has_selection() {
            return self.yank(window, cx);
        }
        let text = self.terminal.selected_text();
        cx.spawn(async move |view, cx| {
            let Some(text) = text.await else {
                return;
            };
            let _ = view.update(cx, |view, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                view.flash_copy(cx);
            });
        })
        .detach();
    }

    /// The end of a selection with the mouse: a middle click pastes it anywhere, and the settings
    /// can put it in the clipboard too.
    pub(crate) fn copy_selected(&self, cx: &mut Context<Self>) {
        let text = self.terminal.selected_text();
        let to_clipboard = Settings::get(cx).copy_on_selection;
        cx.spawn(async move |view, cx| {
            let Some(text) = text.await else {
                return;
            };
            cx.update(|cx| cx.write_to_primary(ClipboardItem::new_string(text.clone())));
            if to_clipboard {
                cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text)));
                let _ = view.update(cx, |view, cx| view.flash_copy(cx));
            }
        })
        .detach();
    }

    /// Shows for a moment what was copied.
    fn flash_copy(&mut self, cx: &mut Context<Self>) {
        self.copied = Settings::get(cx).copy_animation.then(Instant::now);
        cx.notify();
    }

    pub(crate) fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_copy_mode(window, cx);
        self.paste_from(read_clipboard(cx), shortcut_key(window), cx);
    }

    /// A paste that the user did not ask for. The names of files are text here: a script of a
    /// server must not make this computer send a file.
    pub fn paste_for_script(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_copy_mode(window, cx);
        let read = read_clipboard(cx);
        let read = cx.background_spawn(async move {
            let text = paste::text(&read.await?)?;
            Some(ClipboardItem::new_string(text))
        });
        self.paste_from(read, None, cx);
    }

    pub(crate) fn paste_primary(&mut self, cx: &mut Context<Self>) {
        self.paste_from(cx.read_from_primary_async(), None, cx);
    }

    /// Takes what was dropped here: text is a paste, and the server decides what files are for.
    /// `at` is a place in the window. Without one, the files are for the program.
    pub fn drop_item(
        &mut self,
        item: ClipboardItem,
        at: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        self.end_sequence(cx);
        let content = match paste::files(&item) {
            Some(files) => Content::Files(files, at.and_then(|at| self.server_cell(at))),
            None => Content::of(paste::text(&item)),
        };
        let content = Task::ready(content);
        self.steps.waiting.push_back(Step::Paste(content, None));
        self.go_on(cx);
    }

    pub(crate) fn server_cell(&self, at: Point<Pixels>) -> Option<Cell> {
        let at = self.position(at)?;
        // A cast from a negative number gives 0.
        let (x, y) = (at.x as u16, at.y as u16);
        Some(Cell { x, y })
    }

    /// Pastes when the other program has given its text. Without one the program gets `key`: it
    /// may know what to do with the clipboard.
    pub(crate) fn paste_from(
        &mut self,
        read: Task<Option<ClipboardItem>>,
        key: Option<Key>,
        cx: &mut Context<Self>,
    ) {
        self.end_sequence(cx);
        let is_elsewhere = self.is_elsewhere();
        let content = cx.background_spawn(async move {
            let Some(item) = read.await else {
                return Content::Nothing;
            };
            match paste::files(&item).filter(|_| is_elsewhere) {
                Some(files) => Content::Files(files, None),
                None => Content::of(paste::text(&item)),
            }
        });
        self.steps.waiting.push_back(Step::Paste(content, key));
        self.go_on(cx);
    }

    /// Pastes a text that the app has. As for any other, the user is asked first when it could run
    /// something.
    pub(crate) fn paste_checked(&mut self, text: String, cx: &mut Context<Self>) {
        let content = Task::ready(Content::of(Some(text)));
        self.steps.waiting.push_back(Step::Paste(content, None));
        self.go_on(cx);
    }

    /// Sends an input after the pastes before it.
    pub(crate) fn send(&mut self, input: Input) {
        if self.steps.reading.is_some() || !self.steps.waiting.is_empty() {
            self.steps.waiting.push_back(Step::Input(input));
        } else {
            self.terminal.input(&input);
        }
    }

    /// Does the next steps, up to a paste that must be read or a question to the user.
    pub(crate) fn go_on(&mut self, cx: &mut Context<Self>) {
        while self.steps.reading.is_none()
            && self.question.is_none()
            && let Some(step) = self.steps.waiting.pop_front()
        {
            let (content, key) = match step {
                Step::Input(input) => {
                    self.terminal.input(&input);
                    continue;
                }
                Step::Paste(content, key) => (content, key),
            };
            self.steps.reading = Some(cx.spawn(async move |view, cx| {
                let content = content.await;
                let _ = view.update(cx, |view, cx| {
                    view.steps.reading = None;
                    if view.question.is_some() {
                        let again = Step::Paste(Task::ready(content), key);
                        view.steps.waiting.push_front(again);
                        return;
                    }
                    view.paste_content(content, key, cx);
                    view.go_on(cx);
                });
            }));
        }
    }

    fn paste_content(&mut self, content: Content, key: Option<Key>, cx: &mut Context<Self>) {
        let text = match content {
            Content::Text(text) => text,
            Content::Files(files, at) => return self.give_files(files, at, cx),
            Content::Nothing => {
                if let Some(key) = key {
                    self.terminal.input(&Input::Key(key));
                }
                return;
            }
        };
        if paste::is_risky(&text, self.frame.modes.bracketed_paste) {
            self.ask(Prompt::Paste(text), cx);
        } else {
            self.paste_now(text, cx);
        }
    }

    /// The server types the paths of the files, for the program that runs.
    fn give_files(&mut self, files: Vec<Dropped>, at: Option<Cell>, cx: &mut Context<Self>) {
        self.before_typing(cx);
        let count = files.len();
        let first = match files.first() {
            Some(Dropped::Path(path)) => Some(path.clone()),
            _ => None,
        };
        let given = self.rex.drop_on(&self.session, &self.block, at, files);
        cx.emit(TerminalEvent::Sending(Sending {
            count,
            first,
            control: given.control(),
        }));
        let (done, is_done) = oneshot::channel::<()>();
        cx.spawn(async move |view, cx| {
            let given = given.await;
            drop(done);
            if let Err(error) = given
                && error != rex_client::Error::Cancelled
            {
                let _ = view.update(cx, |_, cx| cx.emit(TerminalEvent::PasteFailed(error)));
            }
        })
        .detach();
        // What is typed goes after the paths, unless they take long to come.
        self.steps.reading = Some(cx.spawn(async move |view, cx| {
            let late = cx.background_executor().timer(MOST_HELD);
            select(is_done, late).await;
            let _ = view.update(cx, |view, cx| {
                view.steps.reading = None;
                view.go_on(cx);
            });
        }));
    }

    /// Nothing is asked any more.
    pub(crate) fn paste_now(&mut self, text: String, cx: &mut Context<Self>) {
        self.before_typing(cx);
        if self.rex.takes_paste(&text) {
            return self.terminal.input(&Input::Paste(text));
        }
        self.terminal.clear_selection();
        self.terminal.scroll(ScrollTo::Bottom);
        let sent = self.rex.paste_large(&self.session, &self.block, text);
        // What is typed waits until the server has all of it.
        self.steps.reading = Some(cx.spawn(async move |view, cx| {
            let sent = sent.await;
            let _ = view.update(cx, |view, cx| {
                view.steps.reading = None;
                match sent {
                    Err(error) if error.code() == Some("refused") => {
                        cx.emit(TerminalEvent::PasteTooLarge);
                    }
                    Err(error) => cx.emit(TerminalEvent::PasteFailed(error)),
                    Ok(()) => {}
                }
                view.go_on(cx);
            });
        }));
    }
}

fn read_clipboard(cx: &Context<TerminalView>) -> Task<Option<ClipboardItem>> {
    let read = cx.read_from_clipboard_async();
    cx.background_spawn(async move { read.await.ok().flatten() })
}

/// What the user did since a paste that is not finished, in order.
#[derive(Default)]
pub struct Steps {
    waiting: VecDeque<Step>,
    reading: Option<Task<()>>,
}

enum Step {
    Input(Input),
    /// What it holds once it is read, and the key to send if there is nothing.
    Paste(Task<Content>, Option<Key>),
}

/// What a paste or a drop holds for the block.
enum Content {
    Text(String),
    Files(Vec<Dropped>, Option<Cell>),
    Nothing,
}

impl Content {
    fn of(text: Option<String>) -> Self {
        text.map_or(Self::Nothing, Self::Text)
    }
}

/// How long the keys wait for the paths of files.
const MOST_HELD: Duration = Duration::from_millis(500);

/// Files on their way to a block.
#[derive(Clone)]
pub struct Sending {
    pub count: usize,
    /// The first one, if it is a file of this computer.
    pub first: Option<PathBuf>,
    pub control: TransferControl,
}

/// The key of the shortcut that runs now, for the program. `None` from a menu.
fn shortcut_key(window: &Window) -> Option<Key> {
    let raw = gpui::raw_key()?;
    let modifiers = window.modifiers();
    let keystroke = Keystroke {
        modifiers,
        key: raw.unshifted.map(String::from).unwrap_or_default(),
        key_char: None,
    };
    let (capslock, action) = (window.capslock(), KeyAction::Press);
    Some(keys::key(
        raw,
        Some(&keystroke),
        modifiers,
        capslock,
        action,
    ))
}
