//! The view: what it keeps, and what the app calls.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use dinorex_term::{CursorDefaults, CursorShape, Frame, Rgb, ScrollTo, Status, Terminal, Toward};
use dinorex_ui::{
    CursorStyle, Fonts as InstalledFonts, PaddingColor, Settings, TerminalColors, Theme,
};
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, Hsla, IntoElement, KeyContext,
    ParentElement, Pixels, Point, Render, SharedString, Styled, Subscription, Task, Window, canvas,
    div, prelude::*,
};
use rex_client::{BlockEvent, BlockId, DragItem, Input, Rex, SessionId};

use crate::actions::*;
use crate::blink::Blink;
use crate::clipboard::{Sending, Steps};
use crate::clipboard_read;
use crate::copy_mode::CopyMode;
use crate::cursor_glide::{self, CursorGlide};
use crate::cursor_trail;
use crate::drag_out::DragOut;
use crate::drawing::dim;
use crate::files::ServerFiles;
use crate::find_bar::FindBar;
use crate::font_size;
use crate::fonts::Fonts;
use crate::grid::{Grid, Padding};
use crate::images::ImageCache;
use crate::ink::Ink;
use crate::leader::{leader, set_leader};
use crate::links::Links;
use crate::mouse::Mouse;
use crate::opening::Opening;
use crate::program_color::Edges;
use crate::prompt::Question;
use crate::row::{self, RowCache};
use crate::scroll::{Glide, Scrollbar};
use crate::shape::Shaper;

/// What happens in a terminal, for the app. Most come with a drawing: for the title and the end of
/// a hidden terminal, look at the state of the [`Rex`] client.
#[derive(Clone)]
pub enum TerminalEvent {
    /// The program set another title. It can be empty.
    Title(Arc<str>),
    Bell,
    /// Open this address or file. The user has already agreed if it is not what the text shows,
    /// or if the file could run.
    Open(dinorex_term::Target),
    /// The settings say to never open links of this kind, such as `ssh`.
    LinkRefused(String),
    /// Open this file, that is not on this computer. Give the copy to [`TerminalView::open_file`].
    OpenElsewhere(PathBuf),
    /// Show these without opening them, from the one with this number. The files are the ones of
    /// the terminal: see [`TerminalView::is_elsewhere`].
    Preview(Vec<dinorex_term::Target>, usize),
    /// Files go to the block. It types their paths when they are all there.
    Sending(Sending),
    /// The pointer drags these out of the block.
    DragOut(Vec<DragItem>),
    /// The right button was pressed here, in the window, and the program does not use it.
    /// If there is a link, the menu can start with [`OpenLink`] and [`CopyLink`],
    /// and with [`RevealLink`] for a file.
    Menu {
        position: Point<Pixels>,
        link: Option<dinorex_term::Target>,
    },
    /// An input method wrote something, or a paste came: the keys before are not a shortcut.
    Written,
    /// An input method wrote this in copy mode, and the keys of the mode are shortcuts of the app.
    CopyModeCharacter(char),
    /// The user clicked on the pane: give it the focus of the layout.
    Focused,
    /// See [`TerminalView::program_color`].
    ProgramColor,
    /// The program ended, with this code. The screen stays.
    Exited(i64),
    /// Nothing more will come from the block. The text says why, if it is an error.
    Closed(Option<String>),
    /// The server does not take a paste this large.
    PasteTooLarge,
    /// The program that asked for the clipboard is not there any more: it was not given.
    ClipboardKept,
    /// A large paste did not arrive.
    PasteFailed(rex_client::Error),
}

pub struct TerminalView {
    pub(crate) rex: Rex,
    pub(crate) session: SessionId,
    pub(crate) block: BlockId,
    pub(crate) terminal: Terminal,
    pub(crate) focus: FocusHandle,
    /// The last frame that was drawn.
    pub(crate) frame: Arc<Frame>,

    pub(crate) shaper: Option<Shaper>,
    pub(crate) rows: RowCache,
    pub(crate) images: ImageCache,
    /// Where the cells were in the last drawing.
    pub(crate) grid: Option<Grid>,

    /// The one that the program gives to all of the terminal.
    program_color: Option<Rgb>,
    visible: bool,
    pub(crate) inactive: bool,
    pub(crate) moving: bool,
    pub(crate) padding: Option<Padding>,
    /// Points added to the size of the text, in this pane only.
    pub(crate) font_change: f32,
    /// The program was told that it has the focus.
    pub(crate) told_focus: bool,
    /// When we last asked for the block.
    claimed: Option<Instant>,

    cursor_defaults: CursorDefaults,
    pub(crate) blink: Blink,
    pub(crate) cursor_glide: CursorGlide,
    /// The end of the trail.
    pub(crate) cursor_trail: CursorGlide,
    pub(crate) glide: Glide,
    pub(crate) scrollbar: Scrollbar,
    pub(crate) scrollbar_timer: Option<Task<()>>,
    pub(crate) mouse: Mouse,
    pub(crate) links: Links,
    pub(crate) server_files: Option<Arc<ServerFiles>>,
    pub(crate) drag_out: Option<DragOut>,
    /// The keys that the program saw go down, by evdev code.
    pub(crate) pressed_keys: Vec<u32>,
    /// What the user types while it may be the start of a shortcut.
    pub(crate) kept: Option<Vec<Input>>,
    pub(crate) ignores_text: bool,
    pub(crate) copy_keys_are_outside: bool,
    /// What an input method shows before it sends it.
    pub(crate) preedit: String,
    pub(crate) opening: Opening,
    pub(crate) question: Option<Question>,
    /// See [`TerminalView::set_host`].
    pub(crate) host: Option<SharedString>,
    pub(crate) steps: Steps,
    pub(crate) last_key: Option<Instant>,
    pub(crate) copied: Option<Instant>,
    pub(crate) find_bar: Option<FindBar>,
    pub(crate) copying: Option<CopyMode>,
    /// Copy mode is over, but its last frame stays for the flash.
    pub(crate) leaving_copy_mode: Option<Task<()>>,

    _frames: Task<()>,
    _queries: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<TerminalEvent> for TerminalView {}

impl Focusable for TerminalView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// What the app calls.
impl TerminalView {
    /// Opens a terminal block. It only fails when `rex` is closed.
    pub fn open(
        rex: &Rex,
        session: &SessionId,
        block: &BlockId,
        window: &mut Window,
        cx: &mut App,
    ) -> rex_client::Result<Entity<Self>> {
        let terminal = Terminal::open(rex, session, block, cursor_defaults(cx))?;
        Ok(cx.new(|cx| Self::new(terminal, rex, session, block, window, cx)))
    }

    pub(crate) fn new(
        terminal: Terminal,
        rex: &Rex,
        session: &SessionId,
        block: &BlockId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        let subscriptions = vec![
            cx.on_focus(&focus, window, |view, window, cx| {
                view.claim(cx);
                view.tell_focus(window);
                cx.notify();
            }),
            cx.on_blur(&focus, window, |view, window, cx| {
                view.preedit.clear();
                view.pressed_keys.clear();
                view.tell_focus(window);
                cx.notify();
            }),
            cx.observe_window_activation(window, |view, window, cx| {
                if window.is_window_active() && view.visible {
                    view.claim(cx);
                }
                view.tell_focus(window);
                cx.notify();
            }),
            cx.observe_global::<Theme>(|view, cx| {
                view.send_theme(cx);
                view.rows.clear();
                view.follow_settings(cx);
            }),
            cx.observe_global::<Settings>(Self::follow_settings),
            // The same names can now be other files.
            cx.observe_global::<InstalledFonts>(|view, cx| {
                view.shaper = None;
                cx.notify();
            }),
            Self::follow_font_size(cx),
        ];
        let mut view = TerminalView {
            rex: rex.clone(),
            session: session.clone(),
            block: block.clone(),
            _frames: follow_frames(&terminal, cx),
            _queries: clipboard_read::follow(&terminal, cx),
            terminal,
            focus,
            frame: Arc::default(),
            shaper: None,
            rows: RowCache::default(),
            images: ImageCache::default(),
            grid: None,
            program_color: None,
            visible: true,
            inactive: false,
            moving: false,
            padding: None,
            font_change: 0.0,
            told_focus: false,
            claimed: None,
            cursor_defaults: cursor_defaults(cx),
            blink: Blink::default(),
            cursor_glide: CursorGlide::lasting(cursor_glide::LASTS),
            cursor_trail: CursorGlide::lasting(cursor_trail::LASTS),
            glide: Glide::default(),
            scrollbar: Scrollbar::default(),
            scrollbar_timer: None,
            mouse: Mouse::default(),
            links: Links::default(),
            server_files: None,
            drag_out: None,
            pressed_keys: Vec::new(),
            kept: None,
            ignores_text: false,
            copy_keys_are_outside: false,
            preedit: String::new(),
            opening: Opening::default(),
            question: None,
            host: None,
            steps: Steps::default(),
            last_key: None,
            copied: None,
            find_bar: None,
            copying: None,
            leaving_copy_mode: None,
            _subscriptions: subscriptions,
        };
        view.wait_for_output(cx);
        view.follow_settings(cx);
        view
    }

    /// Shows another stream of the same block.
    pub(crate) fn set_terminal(&mut self, terminal: Terminal, cx: &mut Context<Self>) {
        self._frames = follow_frames(&terminal, cx);
        self._queries = clipboard_read::follow(&terminal, cx);
        self.terminal = terminal;
        self.links.forget();
        self.copying = None;
        self.leaving_copy_mode = None;
        self.search_again(cx);
        self.watch_status(cx);
        self.watch_color(cx);
        self.wait_for_output(cx);
        cx.notify();
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    /// The user types in this pane: in the terminal, or in its find bar.
    pub fn has_focus(&self, window: &Window, cx: &App) -> bool {
        self.focus.is_focused(window) || self.is_typing_search(window, cx)
    }

    /// Say false when the tab of the terminal is hidden.
    pub fn set_visible(&mut self, visible: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        self.terminal.set_visible(visible);
        if visible {
            // Another window can have taken the block meanwhile: the next drawing claims it.
            self.grid = None;
            // A hidden terminal says nothing.
            self.wait_for_output(cx);
        } else {
            self.let_go();
            self.blink.set_needed(None, cx);
            self.glide.stop();
            self.images.clear(window);
        }
        cx.notify();
    }

    /// The look of a pane without the focus, in a window that shows several.
    pub fn set_inactive(&mut self, inactive: bool, cx: &mut Context<Self>) {
        if self.inactive != inactive {
            self.inactive = inactive;
            cx.notify();
        }
    }

    /// The name of the other computer whose programs are in here. The questions name it, and its
    /// programs always ask before they read the clipboard.
    pub fn set_host(&mut self, host: Option<SharedString>) {
        self.host = host;
    }

    /// Say true while the pane is on its way to another place: the scrollbar hides.
    pub fn set_moving(&mut self, moving: bool, cx: &mut Context<Self>) {
        if self.moving != moving {
            self.moving = moving;
            cx.notify();
        }
    }

    /// The server gave its id to a block that was opened with a pending one.
    pub fn set_block(&mut self, block: &BlockId, cx: &mut Context<Self>) {
        if leader(&self.block, cx) == Some(cx.entity()) {
            set_leader(block, cx.weak_entity(), cx);
        }
        self.block = block.clone();
    }

    /// The space around the cells. `None`: the one of the settings.
    pub fn set_padding(&mut self, padding: Option<Padding>, cx: &mut Context<Self>) {
        if self.padding != padding {
            self.padding = padding;
            cx.notify();
        }
    }

    /// Events of this block that the server sends to the client.
    pub fn block_event(&mut self, event: &BlockEvent, cx: &mut Context<Self>) {
        match event {
            BlockEvent::Bell => cx.emit(TerminalEvent::Bell),
            BlockEvent::Copied(text) => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
            }
            _ => {}
        }
    }

    /// The middle of a cell, in the window. `None` until it is drawn.
    pub fn cell_center(&self, column: u16, row: u16) -> Option<Point<Pixels>> {
        let grid = self.grid.as_ref()?;
        Some(grid.place(f32::from(column) + 0.5, f32::from(row) + 0.5))
    }

    /// The background of a program that paints the whole terminal, or that changes the color of the
    /// terminal. It is already faded in a pane without the focus.
    pub fn program_color(&self, cx: &App) -> Option<Hsla> {
        let color = row::color(self.program_color?);
        Some(match self.inactive {
            true => dim(cx).apply(color),
            false => color,
        })
    }

    pub fn block(&self) -> &BlockId {
        &self.block
    }

    pub fn session(&self) -> &SessionId {
        &self.session
    }

    /// Whether the view waits for the answer to a question: the keys go to it.
    pub fn is_asking(&self) -> bool {
        self.question.is_some()
    }

    pub fn status(&self) -> &Status {
        &self.frame.status
    }

    pub fn title(&self) -> &str {
        &self.frame.title
    }

    /// Moves the view through the scrollback, up if negative.
    pub fn scroll_lines(&mut self, lines: f64, cx: &mut Context<Self>) {
        self.scroll_to(ScrollTo::Lines(lines), cx);
    }

    /// The same by pages: 0.5 is half a page.
    pub fn scroll_pages(&mut self, pages: f64, cx: &mut Context<Self>) {
        self.scroll_to(ScrollTo::Pages(pages), cx);
    }

    /// How many lines of the scrollback are above the view.
    pub fn first_line(&self) -> f64 {
        self.frame.scroll.top
    }

    /// Scrolls to the prompt above, if the shell marks its prompts. In copy mode the cursor goes
    /// there.
    pub fn previous_prompt(&mut self, cx: &mut Context<Self>) {
        self.jump_to_prompt(Toward::Older, cx);
    }

    pub fn next_prompt(&mut self, cx: &mut Context<Self>) {
        self.jump_to_prompt(Toward::Newer, cx);
    }

    fn jump_to_prompt(&mut self, toward: Toward, cx: &mut Context<Self>) {
        self.glide.stop();
        self.terminal.jump_to_prompt(toward);
        self.show_scrollbar(cx);
    }

    pub fn has_selection(&self) -> bool {
        self.frame.has_selection
    }
}

/// Size, colors and ownership.
impl TerminalView {
    /// Takes what is new in the settings: fonts, colors of text, cursor. The drawing reads the
    /// others each time.
    fn follow_settings(&mut self, cx: &mut Context<Self>) {
        let settings = Settings::get(cx);
        self.rows.set_ink(Ink::new(settings, Theme::get(cx)));
        let fonts = Fonts::new(settings, cx.text_system());
        self.shaper.take_if(|shaper| *shaper.fonts() != fonts);
        self.watch_color(cx);
        let cursor = cursor_defaults(cx);
        if self.cursor_defaults != cursor {
            self.cursor_defaults = cursor;
            self.terminal.set_cursor_defaults(cursor);
        }
        cx.notify();
    }

    /// Makes the block follow the size and the colors of this window.
    pub(crate) fn claim(&mut self, cx: &mut Context<Self>) {
        set_leader(&self.block, cx.weak_entity(), cx);
        if !self.rex.state().owns(&self.block) {
            let blocks = std::slice::from_ref(&self.block);
            self.claimed = Some(Instant::now());
            report(self.rex.own_blocks(&self.session, blocks), "own the block");
        }
        self.send_theme(cx);
        self.send_size(cx);
    }

    /// Takes the block back from another window when the user does something here.
    pub(crate) fn claim_if_lost(&mut self, cx: &mut Context<Self>) {
        // The answer to the last request may still be on its way.
        let asked = |at: Instant| at.elapsed() < Duration::from_secs(1);
        if !self.claimed.is_some_and(asked) && !self.rex.state().owns(&self.block) {
            self.claim(cx);
        }
    }

    pub(crate) fn send_size(&self, cx: &Context<Self>) {
        let leader = leader(&self.block, cx);
        if leader.is_some_and(|leader| leader != cx.entity()) {
            return;
        }
        if let Some(grid) = &self.grid {
            let size = grid.term_size();
            let sent = self.rex.resize_terminal(&self.session, &self.block, size);
            report(sent, "resize the terminal");
        }
    }

    fn send_theme(&self, cx: &App) {
        let theme = Theme::get(cx);
        let theme = server_theme(&theme.terminal, theme.is_terminal_dark());
        let sent = self.rex.set_theme(&self.session, &self.block, &theme);
        report(sent, "set the colors");
    }

    fn tell_focus(&mut self, window: &Window) {
        let focused = self.focus.is_focused(window) && window.is_window_active();
        if focused != self.told_focus {
            self.told_focus = focused;
            // A pane also loses the focus when it closes: the server no longer knows it then.
            if self.rex.state().session_of(&self.block).is_some() {
                self.terminal.input(&Input::Focus(focused));
            }
        }
    }

    fn frame_arrived(&mut self, cx: &mut Context<Self>) {
        self.watch_status(cx);
        self.watch_color(cx);
        cx.notify();
    }

    fn watch_color(&mut self, cx: &mut Context<Self>) {
        let setting = Settings::get(cx).padding_color;
        let frame = self.terminal.peek();
        let own = frame.colors.background;
        let is_own = !frame.lines.is_empty()
            && setting != PaddingColor::Off
            && row::color(own) != gpui::rgb(Theme::get(cx).terminal.background).into();
        let edges = Edges::of(&frame, setting);
        let color = edges.color.or(is_own.then_some(own));
        if self.program_color != color {
            self.program_color = color;
            cx.emit(TerminalEvent::ProgramColor);
        }
    }

    /// Keeps the frame that is drawn now, and tells the app what is new in it.
    pub(crate) fn follow(&mut self, frame: &Arc<Frame>, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.frame, frame.clone());
        if before.title != frame.title {
            cx.emit(TerminalEvent::Title(frame.title.clone()));
        }
        if before.status != frame.status {
            match &frame.status {
                Status::Exited(code) => cx.emit(TerminalEvent::Exited(*code)),
                Status::Ended(reason) => cx.emit(TerminalEvent::Closed(reason.clone())),
                _ => {}
            }
        }
        let was_up = !before.scroll.at_bottom() || !frame.scroll.at_bottom();
        if before.scroll.top != frame.scroll.top && was_up && before.scroll.total > 0 {
            self.show_scrollbar(cx);
        }
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.terminal.frame();
        self.follow(&frame, cx);
        let view = cx.entity();
        let painted = view.clone();
        let content = canvas(
            move |bounds, window, cx| view.update(cx, |view, cx| view.prepare(bounds, window, cx)),
            move |bounds, prepared, window, cx| prepared.paint(bounds, &painted, window, cx),
        );
        let context = if self.is_copying() {
            KeyContext::parse(&format!("{KEY_CONTEXT} {COPY_MODE_CONTEXT}"))
        } else {
            KeyContext::parse(KEY_CONTEXT)
        };
        let terminal = div()
            .size_full()
            .track_focus(&self.focus)
            .key_context(context.unwrap_or_default())
            .on_action(cx.listener(Self::copy))
            .on_action(|_: &Cut, _, _| {})
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(|view, _: &SelectAll, _, _| view.terminal.select_all()))
            .on_action(cx.listener(|view, _: &OpenLink, _, cx| view.open_link(cx)))
            .on_action(cx.listener(|view, _: &CopyLink, _, cx| view.copy_link(cx)))
            .on_action(cx.listener(|view, _: &RevealLink, _, cx| view.reveal_link(cx)))
            .on_action(cx.listener(|view, _: &PreviewLink, _, cx| view.preview_link(cx)))
            .on_action(cx.listener(Self::scroll_page_up))
            .on_action(cx.listener(Self::scroll_page_down))
            .on_action(cx.listener(Self::scroll_to_top))
            .on_action(cx.listener(Self::scroll_to_bottom))
            .on_action(cx.listener(|view, _: &IncreaseFontSize, _, cx| {
                view.change_font_size(1.0, cx);
            }))
            .on_action(cx.listener(|view, _: &DecreaseFontSize, _, cx| {
                view.change_font_size(-1.0, cx);
            }))
            .on_action(cx.listener(|view, _: &ResetFontSize, _, cx| view.reset_font_size(cx)))
            .on_action(|_: &IncreaseAllFontSizes, _, cx| font_size::change_all(1.0, cx))
            .on_action(|_: &DecreaseAllFontSizes, _, cx| font_size::change_all(-1.0, cx))
            .on_action(|_: &ResetAllFontSizes, _, cx| font_size::reset_all(cx))
            .on_key_down(cx.listener(Self::key_down))
            .on_key_up(cx.listener(Self::key_up))
            .on_modifiers_changed(cx.listener(Self::modifiers_changed))
            .child(content.size_full());
        // What is over the terminal is beside it here: its keys do not go to the program.
        div()
            .size_full()
            .relative()
            .child(terminal)
            .children(self.render_copy_badge(cx))
            .children(self.render_find_bar(window, cx))
            .children(self.render_opening(window, cx))
            .children(self.render_prompt(window, cx))
    }
}

/// Draws again for each new frame, for as long as the task lives.
fn follow_frames(terminal: &Terminal, cx: &Context<TerminalView>) -> Task<()> {
    let mut frames = terminal.frames();
    cx.spawn(async move |view, cx| {
        while frames.changed().await {
            if view.update(cx, |view, cx| view.frame_arrived(cx)).is_err() {
                return;
            }
        }
    })
}

/// The cursor of programs that do not ask for one.
pub(crate) fn cursor_defaults(cx: &App) -> CursorDefaults {
    let settings = Settings::get(cx);
    CursorDefaults {
        shape: Some(cursor_shape(settings.cursor_style)),
        blinking: Some(settings.blink_interval().is_some()),
    }
}

pub(crate) fn cursor_shape(style: CursorStyle) -> CursorShape {
    match style {
        CursorStyle::Block => CursorShape::Block,
        CursorStyle::Bar => CursorShape::Bar,
        CursorStyle::Underline => CursorShape::Underline,
    }
}

fn server_theme(colors: &TerminalColors, dark: bool) -> rex_client::Theme {
    let hex = |color: u32| format!("{color:06X}");
    let palette = (0..=u8::MAX).filter_map(|index| Some((index, colors.numbered(index)?)));
    rex_client::Theme {
        foreground: hex(colors.foreground),
        background: hex(colors.background),
        cursor: hex(colors.cursor),
        palette: palette
            .map(|(index, color)| format!("{index}={}", hex(color)))
            .collect(),
        scheme: if dark { "dark" } else { "light" }.to_string(),
    }
}

/// These calls only fail when the client is closed: the app shows that already.
pub(crate) fn report(result: rex_client::Result<()>, what: &str) {
    if let Err(error) = result {
        log::debug!("could not {what}: {error}");
    }
}
