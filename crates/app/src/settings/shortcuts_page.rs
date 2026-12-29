//! Every action with its keys. The keys are recorded by the recorder of the palette.

use super::files::open_file;
use super::page::problem_card;
use super::screen::{INSET, Question, Screen};
use crate::actions::{self, Call};
use crate::keymap::{self, Binding, Key, Press, readable_keys};
use crate::palette::{Heard, Recorder, bindings_of, origin};
use dinorex_ui::controls::{button, card, marked_text, search_box, setting_row, sheet};
use dinorex_ui::{
    Icon, Notice, NoticeKind, PillKind, ShowBar, TextRole, Theme, Tooltip, Typography, icon_button,
    keycap, scroll_bar,
};
use gpui::{
    AnyElement, App, AppContext, ClipboardItem, Context, Entity, FocusHandle, Focusable,
    IntoElement, KeyDownEvent, MouseButton, ParentElement, Pixels, Render, ScrollStrategy,
    SharedString, Styled, UniformListScrollHandle, WeakEntity, Window, div, prelude::*, px,
    uniform_list,
};
use gpui_base::input::{InputEvent, InputState};
use std::rc::Rc;

const ROW: Pixels = px(34.);

/// A line of the list.
#[derive(Clone, Debug, PartialEq)]
enum Line {
    Category(SharedString),
    Action(ActionLine),
}

#[derive(Clone, Debug, PartialEq)]
struct ActionLine {
    name: SharedString,
    title: SharedString,
    bindings: Vec<Binding>,
    is_changed: bool,
    /// Some of its keys do something else too.
    has_conflict: bool,
}

pub struct ShortcutsPage {
    screen: WeakEntity<Screen>,
    filter: Entity<InputState>,
    /// The keys that the user has pressed to find what they do. `None`: they search by name.
    pressed: Option<Vec<Key>>,
    /// It has the keyboard while the user presses them.
    press_focus: FocusHandle,
    scroll: UniformListScrollHandle,
    lines: Rc<[Line]>,
    /// The place of the action under the arrows.
    selected: usize,
    /// The action whose shortcuts are open.
    opened: Option<Call>,
    sheet_focus: FocusHandle,
    recorder: Option<Recorder>,
    problem: Option<SharedString>,
}

impl ShortcutsPage {
    pub fn new(screen: WeakEntity<Screen>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Name or keys"));
        cx.subscribe_in(&filter, window, |this, _, event, window, cx| match event {
            InputEvent::Change => {
                this.pressed = None;
                this.refresh(cx);
                this.select(1, true);
            }
            InputEvent::PressEnter { .. } => this.open_selected(window, cx),
            _ => {}
        })
        .detach();
        let shortcuts = keymap::shared(cx).clone();
        cx.observe(&shortcuts, |this, _, cx| this.refresh(cx))
            .detach();
        let mut this = Self {
            screen,
            filter,
            pressed: None,
            press_focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            lines: Rc::default(),
            selected: 1,
            opened: None,
            sheet_focus: cx.focus_handle(),
            recorder: None,
            problem: None,
        };
        this.refresh(cx);
        this
    }

    pub fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filter.focus_handle(cx).focus(window, cx);
        self.filter
            .update(cx, |filter, cx| filter.select_all(window, cx));
    }

    /// The settings close.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.recorder = None;
        self.opened = None;
        self.problem = None;
        cx.notify();
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let search = self.filter.read(cx).value().trim().to_owned();
        self.lines = lines(&search, self.pressed.as_deref(), cx).into();
        self.selected = self.selected.min(self.lines.len().saturating_sub(1));
        if let Some(Line::Category(_)) = self.lines.get(self.selected) {
            self.select(self.selected, true);
        }
        cx.notify();
    }

    /// Selects this line, or the next one that is an action.
    fn select(&mut self, line: usize, forward: bool) {
        let is_action = |line: &usize| matches!(self.lines.get(*line), Some(Line::Action(_)));
        let next = match forward {
            true => (line..self.lines.len()).find(is_action),
            false => (0..=line).rev().find(is_action),
        };
        if let Some(next) = next {
            self.selected = next;
            // The name of the category too, above the first one.
            let shown = if next == 1 { 0 } else { next };
            self.scroll.scroll_to_item(shown, ScrollStrategy::Nearest);
        }
    }

    fn open_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Line::Action(line)) = self.lines.get(self.selected) {
            self.open(line.name.clone(), window, cx);
        }
    }

    fn open(&mut self, name: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.problem = None;
        self.opened = Some(Call {
            name,
            args: Default::default(),
        });
        self.sheet_focus.focus(window, cx);
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.opened = None;
        self.problem = None;
        self.find(window, cx);
        cx.notify();
    }

    fn record(
        &mut self,
        call: Call,
        old: Option<Binding>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let recorder = Recorder::new(call, old, cx);
        recorder.focus(window, cx);
        self.problem = None;
        self.recorder = Some(recorder);
        cx.notify();
    }

    /// Gives a key to what waits for one. Returns false when nothing does.
    pub fn hear(&mut self, press: &Press, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(mut recorder) = self.recorder.take() {
            // The user has gone to something else.
            if !recorder.has_focus(window) {
                cx.notify();
                return false;
            }
            let is_used = !recorder.others(cx).is_empty();
            match recorder.press(press, is_used) {
                Heard::Nothing => self.recorder = Some(recorder),
                Heard::Cancel => self.sheet_focus.focus(window, cx),
                Heard::Save => {
                    self.problem = recorder.save(cx).err().map(Into::into);
                    self.sheet_focus.focus(window, cx);
                }
            }
            cx.notify();
            return true;
        }
        if self.pressed.is_none() || !self.press_focus.is_focused(window) {
            return false;
        }
        if press.is_escape() {
            self.pressed = None;
            self.refresh(cx);
            self.find(window, cx);
            return true;
        }
        if !press.held {
            self.press_to_find(press, cx);
        }
        true
    }

    /// A key goes on with a sequence if there is one, or starts again.
    fn press_to_find(&mut self, press: &Press, cx: &mut Context<Self>) {
        let keymap = keymap::get(cx).keymap().clone();
        let before = self.pressed.take().unwrap_or_default();
        let is_used = |keys: &Vec<Key>| {
            let mut bindings = keymap.bindings.iter();
            bindings.any(|binding| binding.keys.starts_with(keys))
        };
        let with = |before: &[Key]| {
            // The same key has several names: the one that finds something is the good one.
            let tries = press
                .names
                .iter()
                .map(|key| [before, std::slice::from_ref(key)].concat());
            tries.into_iter().find(is_used)
        };
        let found = with(&before).or_else(|| with(&[]));
        self.pressed =
            Some(found.unwrap_or_else(|| press.names.first().cloned().into_iter().collect()));
        self.refresh(cx);
        self.select(1, true);
    }

    /// What is over the whole panel: the recorder, or the shortcuts of an action.
    pub fn over(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some(recorder) = self.recorder(window, cx) {
            return Some(recorder.into_any_element());
        }
        let call = self.opened.as_ref()?;
        Some(self.sheet(call, cx).into_any_element())
    }

    fn recorder(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let recorder = self.recorder.as_ref()?;
        let card = recorder.card(px(440.), window, cx).relative();
        let layer = div()
            .absolute()
            .inset_0()
            .flex()
            .items_start()
            .justify_center()
            .occlude()
            .bg(gpui::black().opacity(0.3))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.recorder = None;
                    this.sheet_focus.focus(window, cx);
                    cx.notify();
                }),
            )
            .child(card);
        Some(layer)
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let in_filter = self.filter.focus_handle(cx).is_focused(window);
        if !in_filter || event.keystroke.modifiers.modified() {
            return;
        }
        match event.keystroke.key.as_str() {
            "down" => self.select(self.selected + 1, true),
            "up" => self.select(self.selected.saturating_sub(1), false),
            "pagedown" => self.select(
                (self.selected + 10).min(self.lines.len().saturating_sub(1)),
                false,
            ),
            "pageup" => self.select(self.selected.saturating_sub(10), true),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn top(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_pressing = self.pressed.is_some();
        let surfaces = &Theme::get(cx).surfaces;
        let field = match &self.pressed {
            None => search_box(&self.filter, px(250.), window, cx).into_any_element(),
            Some(keys) => div()
                .track_focus(&self.press_focus)
                .flex()
                .items_center()
                .w(px(250.))
                .h(px(28.))
                .px(px(10.))
                .rounded(px(14.))
                .bg(surfaces.text.opacity(0.07))
                .text_color(surfaces.text_secondary)
                .map(|field| match keys.is_empty() {
                    true => field.child("Press the keys to find"),
                    false => field.child(keycap(readable_keys(keys), cx)),
                })
                .into_any_element(),
        };
        let press = icon_button("press", Icon::Command)
            .page()
            .active(is_pressing)
            .tooltip(Tooltip::new("Find by Pressing Keys"))
            .on_click(cx.listener(|this, _, window, cx| {
                match this.pressed.take() {
                    None => {
                        this.pressed = Some(Vec::new());
                        this.press_focus.focus(window, cx);
                    }
                    Some(_) => this.find(window, cx),
                }
                this.refresh(cx);
            }));
        let config = keymap::get(cx).config_here(cx);
        let config = config.map(|file| {
            button("init-lua", "Open init.lua", PillKind::Quiet)
                .on_click(move |_, _, cx| open_file(&file, cx))
        });
        let has_changes = keymap::get(cx).has_changes();
        let copy = button("copy-lua", "Copy as Lua", PillKind::Quiet)
            .disabled(!has_changes)
            .on_click(|_, _, cx| copy_as_lua(cx));
        let reset = button("reset-all", "Reset All…", PillKind::Quiet)
            .disabled(!has_changes)
            .on_click(cx.listener(|this, _, window, cx| {
                let page = cx.weak_entity();
                let question = Question {
                    title: "Reset All Shortcuts?".into(),
                    text: "Your changes are forgotten. The shortcuts of init.lua stay.".into(),
                    button: "Reset".into(),
                    act: Rc::new(move |_, cx| {
                        // It fails when the window has closed.
                        let _ = page.update(cx, |page, cx| {
                            page.act(cx, |shortcuts, cx| shortcuts.reset_all(cx))
                        });
                    }),
                };
                this.ask(question, window, cx);
            }));
        div()
            .flex()
            .flex_none()
            .items_center()
            .flex_wrap()
            .gap(px(8.))
            .px(INSET)
            .pb(px(10.))
            .child(field)
            .child(press)
            .child(div().flex_1())
            .children(config)
            .child(copy)
            .child(reset)
    }

    fn line(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = Theme::get(cx);
        let surfaces = &theme.surfaces;
        let line = match &self.lines[index] {
            Line::Action(line) => line,
            Line::Category(name) => {
                return div()
                    .flex()
                    .items_end()
                    .h(ROW)
                    .px(px(10.))
                    .pb(px(5.))
                    .text_role(TextRole::CardTitle)
                    .child(name.clone())
                    .into_any_element();
            }
        };
        let search = self.filter.read(cx).value();
        /// The others are in the sheet: an action such as "go to a tab" has nine.
        const SHOWN: usize = 4;
        let more = line.bindings.len().saturating_sub(SHOWN);
        let more = (more > 0).then(|| {
            div()
                .flex_none()
                .text_role(TextRole::Caption)
                .text_color(surfaces.text_secondary)
                .child(format!("+{more}"))
        });
        let keys = line.bindings.iter().take(SHOWN).map(|binding| {
            let keys = keycap(readable_keys(&binding.keys), cx);
            match binding.source.as_str() {
                keymap::DEFAULT => keys,
                _ => keys.border_color(theme.palette.accent),
            }
        });
        let dot = line.is_changed.then(|| {
            div()
                .size(px(5.))
                .rounded(px(2.5))
                .bg(theme.palette.accent_solid)
        });
        let source = line.bindings.iter().find(|it| is_of_config(it));
        let source = source.map(|binding| {
            div()
                .text_role(TextRole::Caption)
                .text_color(surfaces.text_secondary)
                .child(binding.source.clone())
        });
        let warning = line.has_conflict.then(|| {
            let icon = Icon::Warning.view(px(13.));
            icon.text_color(theme.palette.warning)
        });
        let name = line.name.clone();
        div()
            .id(index)
            .w_full()
            .flex()
            .items_center()
            .gap(px(7.))
            .h(ROW)
            .px(px(10.))
            .rounded(px(8.))
            .text_role(TextRole::Row)
            .map(|row| match index == self.selected {
                true => row.bg(surfaces.text.opacity(0.08)),
                false => row.hover(|row| row.bg(surfaces.text.opacity(0.04))),
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.selected = index;
                this.open(name.clone(), window, cx);
            }))
            .child(div().flex_shrink(1.).truncate().child(marked_text(
                line.title.clone(),
                &search,
                cx,
            )))
            .children(dot)
            .child(div().flex_1())
            .children(warning)
            .children(source)
            .children(keys)
            .children(more)
            .into_any_element()
    }

    /// The shortcuts of one action.
    fn sheet(&self, call: &Call, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let bindings = bindings_of(&call.name, cx);
        let rows = bindings.iter().enumerate().map(|(index, binding)| {
            let (old, removed) = (binding.clone(), binding.clone());
            let change = button(("change", index), "Change", PillKind::Quiet).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.record(old.call(), Some(old.clone()), window, cx)
                }),
            );
            let remove = button(("remove", index), "Remove", PillKind::Quiet).on_click(
                cx.listener(move |this, _, _, cx| {
                    let removed = removed.clone();
                    this.act(cx, |shortcuts, cx| shortcuts.remove(&removed, cx))
                }),
            );
            setting_row(readable_keys(&binding.keys))
                .about(about(binding, cx))
                .control(div().flex().gap(px(6.)).child(change).child(remove))
        });
        let rows: Vec<_> = rows.collect();
        let is_empty = rows.is_empty();
        let needs_arguments =
            actions::find(&call.name).is_some_and(|action| action.needs_arguments());
        let (added, reset) = (call.clone(), call.name.clone());
        let add =
            button("add", "Add Shortcut…", PillKind::Quiet)
                .disabled(needs_arguments)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.record(added.clone(), None, window, cx)
                }));
        let reset = button("reset", "Reset to Default", PillKind::Quiet)
            .disabled(!keymap::get(cx).is_changed(&call.name))
            .on_click(cx.listener(move |this, _, window, cx| this.reset(&reset, window, cx)));
        let card = card()
            .children(rows)
            .when(is_empty, |card| card.child(setting_row("No shortcut")));
        let quiet = Theme::get(cx).surfaces.text_secondary;
        let note = match (&self.problem, needs_arguments) {
            (Some(problem), _) => Some(problem.clone()),
            (None, true) => {
                Some("It needs a value: a new shortcut for it goes in init.lua.".into())
            }
            (None, false) => None,
        };
        let note = note.map(|note| {
            div()
                .pt(px(10.))
                .px(px(10.))
                .text_role(TextRole::Caption)
                .text_color(quiet)
                .child(note)
        });
        let page = cx.weak_entity();
        let close = move |window: &mut Window, cx: &mut App| {
            // It fails when the window has closed.
            let _ = page.update(cx, |page, cx| page.close(window, cx));
        };
        sheet(actions::title(call, cx), &self.sheet_focus)
            .done(close)
            .child(card)
            .children(note)
            .child(div().flex().gap(px(8.)).pt(px(12.)).child(add).child(reset))
    }

    fn ask(&self, question: Question, window: &mut Window, cx: &mut Context<Self>) {
        let screen = self.screen.clone();
        window.defer(cx, move |window, cx| {
            // It fails when the window has closed.
            let _ = screen.update(cx, |screen, cx| screen.ask(question, window, cx));
        });
    }

    /// Asks first when its keys do something else now, and names all of it.
    fn reset(&mut self, action: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let others = keymap::get(cx).in_the_way(action);
        if others.is_empty() {
            return self.act(cx, |shortcuts, cx| shortcuts.reset(action, cx));
        }
        let text = what_ends(&others, cx);
        let (page, action) = (cx.weak_entity(), action.clone());
        let question = Question {
            title: "Reset This Shortcut?".into(),
            text: text.into(),
            button: "Reset".into(),
            act: Rc::new(move |_, cx| {
                // It fails when the window has closed.
                let _ = page.update(cx, |page, cx| {
                    page.act(cx, |shortcuts, cx| {
                        shortcuts.take_back(&action, &others, cx)
                    })
                });
            }),
        };
        self.ask(question, window, cx);
    }

    fn act(
        &mut self,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut keymap::Shortcuts, &mut Context<keymap::Shortcuts>) -> Result<(), String>,
    ) {
        let shortcuts = keymap::shared(cx).clone();
        self.problem = shortcuts.update(cx, act).err().map(Into::into);
        cx.notify();
    }
}

impl Render for ShortcutsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let top = self.top(window, cx);
        let count = self.lines.len();
        let list = uniform_list(
            "actions",
            count,
            cx.processor(|this, lines: std::ops::Range<usize>, _, cx| {
                lines.map(|line| this.line(line, cx)).collect::<Vec<_>>()
            }),
        );
        let list = list.size_full().px(INSET).track_scroll(&self.scroll);
        let list = scroll_bar("bar", list, &self.scroll, ShowBar::Always, cx).size_full();
        let quiet = Theme::get(cx).surfaces.text_secondary;
        // The sheet of an action shows its own.
        let problem = self.problem.clone().filter(|_| self.opened.is_none());
        let problem = problem.map(|problem| {
            let card = problem_card(problem, None, cx);
            div().flex_none().px(INSET).pb(px(10.)).child(card)
        });
        let nothing = (count == 0).then(|| {
            div()
                .absolute()
                .inset_0()
                .pt(px(80.))
                .text_center()
                .text_color(quiet)
                .child("No action has this name or these keys.")
        });
        div()
            .flex()
            .flex_col()
            .size_full()
            .capture_key_down(cx.listener(Self::key))
            .child(top)
            .children(problem)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .pb(px(10.))
                    .child(list)
                    .children(nothing),
            )
    }
}

/// Copies the changes of the user, to paste them in `init.lua`.
pub fn copy_as_lua(cx: &mut App) {
    let lines = keymap::get(cx).as_lua();
    let notice = match lines.is_empty() {
        true => Notice::new(NoticeKind::Info, "No Shortcut of Yours to Copy"),
        false => {
            cx.write_to_clipboard(ClipboardItem::new_string(lines));
            Notice::new(NoticeKind::Done, "Shortcuts Copied").detail("Paste them in init.lua.")
        }
    };
    crate::shell::notify(notice, cx);
}

/// What the user loses when these keys go back to another action.
pub fn what_ends(others: &[Binding], cx: &App) -> String {
    let runs = |other: &Binding| {
        let title = actions::title(&other.call(), cx);
        format!("{} runs \"{title}\"", readable_keys(&other.keys))
    };
    let all: Vec<_> = others.iter().map(runs).collect();
    let end = match others.len() {
        1 => "It will no longer.",
        _ => "They will no longer.",
    };
    format!("{} now. {end}", all.join(", "))
}

fn is_of_config(binding: &Binding) -> bool {
    binding.source != keymap::DEFAULT && binding.source != keymap::SETTINGS
}

/// Who gave a shortcut, where it works, and what else has its keys.
fn about(binding: &Binding, cx: &App) -> String {
    let mut parts = vec![origin(binding)];
    if let Some(mode) = &binding.mode {
        parts.push(format!("in the mode {mode}"));
    }
    if !binding.args.is_empty() {
        parts.push(actions::title(&binding.call(), cx).to_string());
    }
    let other = conflicts(binding, &keymap::get(cx).keymap().bindings).next();
    if let Some(other) = other {
        let title = actions::title(&other.call(), cx);
        parts.push(format!("also for {title}"));
    }
    parts.join(", ")
}

/// The shortcuts that have the same keys for something else. The default ones that share a key do
/// it on purpose: only one of them can act at a time.
fn conflicts<'a>(
    binding: &'a Binding,
    all: &'a [Binding],
) -> impl Iterator<Item = &'a Binding> + 'a {
    let is_default = |binding: &Binding| binding.source == keymap::DEFAULT;
    all.iter().filter(move |other| {
        other.keys == binding.keys
            && other.mode == binding.mode
            && other.call() != binding.call()
            && !(is_default(other) && is_default(binding))
    })
}

fn lines(search: &str, pressed: Option<&[Key]>, cx: &App) -> Vec<Line> {
    let shortcuts = keymap::get(cx);
    let all = &shortcuts.keymap().bindings;
    let search = search.to_lowercase();
    let is_found = |bindings: &[Binding], words: &str| {
        if let Some(pressed) = pressed {
            return bindings.iter().any(|it| it.keys.starts_with(pressed));
        }
        let mut keys = bindings
            .iter()
            .map(|it| readable_keys(&it.keys).to_lowercase());
        let words = words.to_lowercase();
        search.split_whitespace().all(|word| words.contains(word))
            || keys.any(|keys| keys.contains(&search))
    };
    let mut lines = Vec::new();
    let mut add = |category: &str, name: &str, title: &str, keywords: &str| {
        let bindings = all.iter().filter(|binding| binding.action == name);
        let bindings: Vec<_> = bindings.cloned().collect();
        if !is_found(&bindings, &format!("{category} {title} {keywords} {name}")) {
            return;
        }
        let is_new = !lines
            .iter()
            .any(|line| *line == Line::Category(category.to_owned().into()));
        if is_new {
            lines.push(Line::Category(category.to_owned().into()));
        }
        let has_conflict = |binding: &Binding| conflicts(binding, all).next().is_some();
        lines.push(Line::Action(ActionLine {
            name: name.to_owned().into(),
            title: title.to_owned().into(),
            is_changed: shortcuts.is_changed(name),
            has_conflict: bindings.iter().any(has_conflict),
            bindings,
        }));
    };
    let mut ours: Vec<_> = actions::for_people().collect();
    // The list is by category almost everywhere: this keeps its order inside each one.
    ours.sort_by_key(|action| action.category as u8);
    for action in ours {
        let category = format!("{:?}", action.category);
        add(&category, action.name, action.title, action.keywords);
    }
    let mut theirs: Vec<_> = shortcuts.server_actions().iter().collect();
    // The server has them by name: this keeps each category in one piece.
    theirs.sort_by_key(|action| action.block_type().is_none());
    for action in theirs {
        if !action.title.is_empty() {
            let category = match action.block_type() {
                Some(_) => "Blocks",
                None => "init.lua",
            };
            add(category, &action.name, &action.title, &action.keywords);
        }
    }
    lines
}

impl Screen {
    /// Gives a key to the page of the shortcuts, when it waits for one.
    pub fn hear(&mut self, press: &Press, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.shortcuts
            .update(cx, |page, cx| page.hear(press, window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::binding;

    #[test]
    fn only_a_change_makes_a_conflict() {
        let default = |keys, action| Binding {
            source: keymap::DEFAULT.to_owned(),
            ..binding(keys, action)
        };
        let all = [
            default("alt+w", "client.close"),
            default("alt+w", "pane.close"),
            Binding {
                source: keymap::SETTINGS.to_owned(),
                ..binding("alt+t", "pane.zoom")
            },
            default("alt+t", "client.tab.new"),
        ];
        let count = |index: usize| conflicts(&all[index], &all).count();
        assert_eq!([count(0), count(1), count(2), count(3)], [0, 0, 1, 1]);
    }
}
